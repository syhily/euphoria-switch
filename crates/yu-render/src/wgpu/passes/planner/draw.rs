use yu_diag::Diag;
use yu_gfx::BlendMode;
use yu_gfx::TextureRef;

use crate::core::report::code_diag;
use crate::wgpu::device::code;
use crate::wgpu::passes::Draw;
use crate::wgpu::passes::DrawKind;
use crate::wgpu::passes::PlannedPass;
use crate::wgpu::passes::planner::Planner;
use crate::wgpu::passes::push_quad_uv;
use crate::wgpu::passes::quads::QuadRectF;
use crate::wgpu::pipelines::FilterKind;

pub(crate) struct UvDrawDesc {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub alpha: f32,
    pub kind: DrawKind,
    pub uv: [f32; 4],
    pub transition_mask: bool,
    pub exact_style: Option<ExactLayerStyle>,
}

#[derive(Clone, Copy)]
pub(crate) struct ExactLayerStyle {
    pub layer_a: i16,
    pub pixel_alpha: bool,
    pub src_size: (u32, u32),
}

pub(crate) struct QuadDrawDesc<'p> {
    pub texture_id: u64,
    pub view: &'p wgpu::TextureView,
    pub filter: FilterKind,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub alpha: f32,
    pub kind: DrawKind,
    pub exact_style: Option<ExactLayerStyle>,
}

impl Planner<'_> {
    fn draw_signature(&self, draw: &Draw, x: f64, width: f64, height: f64, uv: [f32; 4]) -> Option<u64> {
        use std::hash::Hash;
        use std::hash::Hasher;

        if matches!(draw.kind, DrawKind::Aux { .. }) {
            return None;
        }
        let mut hasher = rustc_hash::FxHasher::default();
        match draw.kind {
            DrawKind::Glyph { over } => over.hash(&mut hasher),
            DrawKind::GlyphMask { over, tint } => {
                over.hash(&mut hasher);
                tint.hash(&mut hasher);
            }
            _ => {}
        }
        draw.blend.code().hash(&mut hasher);
        draw.pixel_alpha.hash(&mut hasher);
        draw.constant_blend.hash(&mut hasher);
        draw.alpha.to_bits().hash(&mut hasher);
        draw.texture_id.hash(&mut hasher);
        self.gpu.version(draw.texture_id).hash(&mut hasher);
        draw.filter.hash(&mut hasher);
        matches!(draw.kind, DrawKind::GroupQuad).hash(&mut hasher);
        x.to_bits().hash(&mut hasher);
        width.to_bits().hash(&mut hasher);
        height.to_bits().hash(&mut hasher);
        uv.iter().for_each(|v| v.to_bits().hash(&mut hasher));
        if let Some(exact) = &draw.exact {
            exact.src_key.hash(&mut hasher);
            self.gpu.version(exact.src_key).hash(&mut hasher);
            exact.layer_a.hash(&mut hasher);
            exact.pixel_alpha.hash(&mut hasher);
            exact.mode_code.hash(&mut hasher);
            exact.t.hash(&mut hasher);
            exact.ta.hash(&mut hasher);
            exact.mask_tex_id.hash(&mut hasher);
            if let Some(mask) = exact.mask_tex_id {
                self.gpu.version(mask).hash(&mut hasher);
            }
            exact.mask_size.hash(&mut hasher);
            exact.mask_flags.hash(&mut hasher);
            exact.linear_filter.hash(&mut hasher);
            exact.x.to_bits().hash(&mut hasher);
            exact.y.to_bits().hash(&mut hasher);
            exact.draw_w.to_bits().hash(&mut hasher);
            exact.draw_h.to_bits().hash(&mut hasher);
            exact.src_size.hash(&mut hasher);
            exact.uv.iter().for_each(|v| v.to_bits().hash(&mut hasher));
            exact.clip_x0.hash(&mut hasher);
            exact.clip_y0.hash(&mut hasher);
            exact.clip_w.hash(&mut hasher);
            exact.clip_h.hash(&mut hasher);
        }
        Some(hasher.finish())
    }

    pub(crate) fn image_ref(&mut self, texture: &TextureRef) -> Result<(u64, u32, u32), Diag> {
        match texture {
            TextureRef::Movie { asset, frame } => {
                let gpu = &mut *self.gpu;
                let textures = &mut *self.textures;
                let id = gpu.ensure_movie(self.ctx, textures, asset, *frame)?;
                let t = gpu.get(id).expect("uploaded movie frame exists");
                Ok((id, t.width, t.height))
            }
            TextureRef::Asset(key) => {
                let gpu = &mut *self.gpu;
                let textures = &mut *self.textures;
                let id = gpu.ensure_asset(self.ctx, textures, key)?;
                let t = gpu.get(id).expect("uploaded asset exists");
                Ok((id, t.width, t.height))
            }
            TextureRef::SolidBlack1x1 => {
                let id = self.gpu.ensure_solid_black(self.ctx)?;
                Ok((id, 1, 1))
            }
            TextureRef::Offscreen(id) => self.group_image(id),
            TextureRef::Snapshot(copy_id) => {
                let target = self
                    .targets
                    .snapshot(*copy_id)
                    .ok_or_else(|| code_diag("snapshot.unsupported"))?;
                Ok((target.id, target.width, target.height))
            }
            TextureRef::None => Err(code_diag("texture.none")),
        }
    }

    pub(crate) fn draw(
        &mut self,
        out: &mut PlannedPass,
        blend: BlendMode,
        params: QuadDrawDesc<'_>,
    ) -> Result<(), Diag> {
        let QuadDrawDesc {
            texture_id,
            view,
            filter,
            x,
            y,
            width,
            height,
            alpha,
            kind,
            exact_style,
        } = params;
        self.draw_uv(
            out,
            blend,
            texture_id,
            view,
            filter,
            UvDrawDesc {
                x,
                y,
                width,
                height,
                alpha,
                kind,
                uv: [0.0, 0.0, 1.0, 1.0],
                transition_mask: false,
                exact_style,
            },
        )
    }

    pub(crate) fn draw_uv(
        &mut self,
        out: &mut PlannedPass,
        blend: BlendMode,
        texture_id: u64,
        view: &wgpu::TextureView,
        filter: FilterKind,
        params: UvDrawDesc,
    ) -> Result<(), Diag> {
        let UvDrawDesc {
            x,
            y,
            width,
            height,
            alpha,
            kind,
            uv,
            transition_mask,
            exact_style,
        } = params;
        let pixel_alpha = exact_style.is_some_and(|es| es.pixel_alpha);
        let simple_raster = self.raster_layers && blend == BlendMode::Normal && !transition_mask;
        let constant_blend = simple_raster && !pixel_alpha;
        let exact_style = if self.exact_compute && !simple_raster {
            exact_style
        } else {
            None
        };
        let ready = if exact_style.is_some() {
            true
        } else if constant_blend {
            self.pipelines.ensure_constant_pipeline(self.ctx)?
        } else {
            self.pipelines.ensure_pipeline(self.ctx, blend, pixel_alpha)?
        };
        if !ready {
            return Err(Diag::fatal(code::TARGET, yu_diag::Boundary::Platform)
                .with_detail(format!("no pipeline built for blend {}", blend.name())));
        }
        self.pipelines.ensure_bind_group(self.ctx, texture_id, view, filter)?;
        if width != 0.0 && height != 0.0 {
            push_quad_uv(
                self.vertices,
                self.dst_width,
                self.dst_height,
                QuadRectF {
                    x,
                    y,
                    width,
                    height,
                    alpha,
                },
                uv,
            );
            let clip_rect: (i32, i32, u32, u32) = {
                let left = if width < 0.0 { x + width } else { x };
                let top = if height < 0.0 { y + height } else { y };
                let clip_x0 = (left.floor() as i64).max(0);
                let clip_y0 = (top.floor() as i64).max(0);
                let clip_x1 = ((left + width.abs()).ceil() as i64).min(i64::from(self.dst_width));
                let clip_y1 = ((top + height.abs()).ceil() as i64).min(i64::from(self.dst_height));
                (
                    clip_x0.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
                    clip_y0.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
                    (clip_x1 - clip_x0).max(0).min(i64::from(u32::MAX)) as u32,
                    (clip_y1 - clip_y0).max(0).min(i64::from(u32::MAX)) as u32,
                )
            };
            let exact = exact_style.map(|es| crate::wgpu::passes::ExactDrawParams {
                src_key: texture_id,
                src_view: view.clone(),
                layer_a: es.layer_a,
                pixel_alpha: es.pixel_alpha,
                mode_code: blend.code(),
                t: 0,
                ta: 0,
                mask_tex_id: None,
                mask_size: (0, 0),
                mask_flags: 0,
                linear_filter: filter == FilterKind::Linear,
                x,
                y,
                draw_w: width,
                draw_h: height,
                src_size: es.src_size,
                uv,
                clip_x0: clip_rect.0,
                clip_y0: clip_rect.1,
                clip_w: clip_rect.2,
                clip_h: clip_rect.3,
            });
            let draw = Draw {
                blend,
                pixel_alpha,
                constant_blend,
                alpha,
                texture_id,
                filter,
                kind,
                exact,
                sig: None,
            };
            let sig = self.draw_signature(&draw, x, width, height, uv);
            out.draws.push(Draw { sig, ..draw });
        }
        self.drawn();
        Ok(())
    }
}
