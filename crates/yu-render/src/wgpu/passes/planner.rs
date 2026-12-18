mod draw;
mod plan_ops;

use super::*;

#[allow(clippy::too_many_arguments)]
pub(crate) struct Planner<'a> {
    pub(crate) ctx: &'a GpuContext,
    pub(crate) frame: &'a CompositorFrame,

    pub(crate) layers: &'a HashMap<&'a LayerId, &'a Layer>,
    pub(crate) textures: &'a mut TextureStore,
    pub(crate) gpu: &'a mut TextureCache,
    pub(crate) pipelines: &'a mut PipelineCache,
    pub(crate) targets: &'a mut TargetSet,
    pub(crate) vertices: &'a mut Vec<Vertex>,
    pub(crate) acc: &'a mut Accum,

    pub(crate) contents: &'a Contents,

    pub(crate) bases: &'a mut BTreeMap<(LayerId, u64), Rc<TexRef>>,

    pub(crate) views: &'a BTreeMap<u64, wgpu::TextureView>,
    pub(crate) transition_bind_groups: &'a mut Vec<wgpu::BindGroup>,
    pub(crate) transition_buffers: &'a mut Vec<wgpu::Buffer>,
    pub(crate) dst_width: u32,
    pub(crate) dst_height: u32,

    pub(crate) counted: bool,

    pub(crate) trace_geometry: bool,
}

impl Planner<'_> {
    pub(crate) fn skip(&mut self, op: &Op, reason: impl Into<String>) {
        if self.counted {
            self.acc.skip(op, reason);
        }
    }
    pub(super) fn drawn(&mut self) {
        if self.counted {
            self.acc.ops_drawn += 1;
        }
    }
    pub(super) fn trace_drawn(&self, op: &Op) {
        if !op_trace() {
            return;
        }
        let desc = match op {
            Op::Layer(l) => format!(
                "LY {} z={} a={} vis={} tex={} fill={:?} content={}",
                l.id.display(),
                l.z,
                l.alpha,
                u8::from(l.visible),
                match &l.texture {
                    yu_gfx::TextureRef::Asset(_) => "asset",
                    yu_gfx::TextureRef::Snapshot(_) => "snap",
                    yu_gfx::TextureRef::SolidBlack1x1 => "solid",
                    yu_gfx::TextureRef::Offscreen(_) => "offs",
                    yu_gfx::TextureRef::Movie { .. } => "movie",
                    yu_gfx::TextureRef::None => "none",
                },
                l.fill,
                self.contents
                    .get(&l.id)
                    .map(|c| format!("{}x{}@{:x}", c.width, c.height, c.tex.id))
                    .unwrap_or_else(|| "base".to_string()),
            ),
            Op::Group(g) => format!(
                "GR {} off={} z={} a={}",
                g.layer.id.display(),
                g.offscreen.display(),
                g.layer.z,
                g.layer.alpha
            ),
            Op::Transition(t) => format!(
                "TR {} z={} a={} t={} ta={} to={}",
                t.layer.id.display(),
                t.layer.z,
                t.layer.alpha,
                t.t,
                t.ta,
                t.to.is_some()
            ),
            Op::Copy(c) => format!("CP {}", c.dest.display()),
            Op::Image(i) => format!(
                "IM {}",
                i.target
                    .as_ref()
                    .map(|t| t.display())
                    .unwrap_or_else(|| i.source.display())
            ),
            Op::Mask(m) => format!("MK {} mask={}", m.layer.id.display(), m.mask.display()),
        };
        eprintln!(
            "[op] f={} dw={} h={} {}",
            self.frame.frame, self.dst_width, self.dst_height, desc
        );
    }
    pub(super) fn plan_transition(
        &mut self,
        op: &Op,
        transition: &yu_gfx::TransitionDraw,
        out: &mut PlannedPass,
    ) -> Result<(), Diag> {
        let layer = &transition.layer;
        if !layer.visible {
            self.skip(op, "invisible");
            return Ok(());
        }
        if let Some(why) = status_reason(op) {
            self.skip(op, why);
            return Ok(());
        }
        let Some(blend) = supported_blend(layer.blend) else {
            self.skip(op, format!("blend.{}", layer.blend.name()));
            return Ok(());
        };

        let from = match self.transition_source(transition.from_layer.as_ref(), &transition.from) {
            Ok(value) => value,
            Err(reason) => {
                self.skip(op, reason);
                return Ok(());
            }
        };
        let mask = match &transition.to {
            Some(to) => {
                let resolved = match transition.to_base.as_ref() {
                    Some(base) => self.transition_source(None, base),
                    None => match transition.to_layer.as_ref() {
                        Some(id) => self.transition_source(Some(id), to),
                        None => self.transition_source(None, to),
                    },
                };
                match resolved {
                    Ok(value) => value,
                    Err(reason) => {
                        self.skip(op, reason);
                        return Ok(());
                    }
                }
            }
            None => {
                return self.plan_layer(op, layer, out);
            }
        };
        let (width, height) = match layer.image_size() {
            Some(size) => (size.width, size.height),
            None => (from.1, from.2),
        };
        let filter = pick_filter(self.frame, from.1, from.2, width, height);

        let per_channel =
            !layer.alpha_aware && layer.alpha >= 256 && transition.ta > 0 && transition.ta < 256;
        let ok = if per_channel {
            self.pipelines
                .ensure_transition_mask_normal_pipeline(self.ctx, 0)?
                && self
                    .pipelines
                    .ensure_transition_mask_normal_pipeline(self.ctx, 1)?
        } else {
            self.pipelines.ensure_psc_pipeline(self.ctx, blend)?
        };
        if !ok {
            self.skip(op, format!("blend.{}", layer.blend.name()));
            return Ok(());
        }
        let sa = shader_alpha(layer.alpha) as f32;

        let (draw_w, draw_h) = match self.contents.for_layer(&layer.id, &layer.texture) {
            Some(content) => match content.display {
                Some((w, h)) => (w, h),
                None => (f64::from(width), f64::from(height)),
            },
            None => (f64::from(width), f64::from(height)),
        };

        let (draw_uv, mask_uv) = (from.3, mask.3);
        let mask_flags = i32::from(transition.mask_transform.reverse)
            | (i32::from(transition.mask_transform.flip_h) << 1)
            | (i32::from(transition.mask_transform.flip_v) << 2);
        let uniform_values: Vec<f32> = vec![
            f32::from(transition.t),
            f32::from(transition.ta),
            sa,
            mask_flags as f32,
            draw_uv[0],
            draw_uv[1],
            draw_uv[2],
            draw_uv[3],
            mask_uv[0],
            mask_uv[1],
            mask_uv[2],
            mask_uv[3],
        ];
        let uniform = wgpu::util::DeviceExt::create_buffer_init(
            &self.ctx.device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("yu-backend-wgpu transition fade"),
                contents: bytemuck::cast_slice(&uniform_values),
                usage: wgpu::BufferUsages::UNIFORM,
            },
        );
        let from_texture = from.4.clone();
        let mask_texture = mask.4.clone();
        let group = self.pipelines.create_transition_bind_group(
            self.ctx,
            &from_texture,
            &mask_texture,
            filter,
            &uniform,
        )?;
        let bind_index = self.transition_bind_groups.len() as u32;
        self.transition_bind_groups.push(group);
        self.transition_buffers.push(uniform);
        let (x, y) = (layer.transform.x, layer.transform.y);
        let (scale_x, scale_y) = layer.affine_scale();
        let draw_w = draw_w * scale_x;
        let draw_h = draw_h * scale_y;
        if draw_w != 0.0 && draw_h != 0.0 {
            for _ in 0..usize::from(per_channel) + 1 {
                push_quad_uv(
                    self.vertices,
                    self.dst_width,
                    self.dst_height,
                    x,
                    y,
                    draw_w,
                    draw_h,
                    sa,
                    draw_uv,
                );
            }
            if per_channel {
                for pass in 0..2 {
                    out.draws.push(Draw {
                        blend,
                        texture_id: from.0,
                        filter,
                        kind: DrawKind::TransitionMaskNormal { bind_index, pass },
                    });
                }
            } else {
                out.draws.push(Draw {
                    blend,
                    texture_id: from.0,
                    filter,
                    kind: DrawKind::TransitionPsc { bind_index },
                });
            }
        }
        self.trace_drawn(op);
        self.drawn();
        Ok(())
    }
}
