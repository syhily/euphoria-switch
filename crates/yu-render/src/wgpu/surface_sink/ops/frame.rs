use std::collections::HashMap;
use std::rc::Rc;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_gfx::FrozenSurface;
use yu_gfx::HoldKind;
use yu_gfx::LayerId;
use yu_gfx::surface::composite::GpuCompositePlan;
use yu_gfx::surface::session::SurfaceOutcome;
use yu_shader::plan::Program;

use crate::wgpu::exact_compose::ExactDrawCall;
use crate::wgpu::exact_compose::ExactGpuParams;
use crate::wgpu::exact_compose::exact_gpu_params;
use crate::wgpu::frame::passes::ExactDrawParams;
use crate::wgpu::pipelines::RenderKey;
use crate::wgpu::surface_sink::inputs::ResidentTexture;
use crate::wgpu::surface_sink::shared::SinkShared;
use crate::wgpu::surfaces::GpuPixels;

pub(crate) fn shared_composite_crop(
    shared: &mut SinkShared,
    spec: &GpuCompositePlan,
    region: yu_gfx::CopyRegion,
    display: yu_gfx::SizeU32,
) -> SurfaceOutcome {
    let composed = match shared.compose(spec) {
        Ok(texture) => texture,
        Err(diag) => {
            log::warn!(target: "yu-render", "[surface-sink] composite falls back to the cpu kernel: {diag}");
            return SurfaceOutcome::Cpu;
        }
    };
    let composed = shared.stage_composed(composed, spec.size);
    match shared.copy_crop(&composed, None, region, display) {
        Ok(outcome) => SurfaceOutcome::Gpu(outcome),
        Err(diag) => {
            log::warn!(target: "yu-render", "[surface-sink] composite crop falls back to the cpu kernel: {diag}");
            SurfaceOutcome::Cpu
        }
    }
}

pub(crate) struct FrameDrawCall<'a> {
    pub(crate) layer: &'a yu_gfx::Layer,
    pub(crate) src: GpuPixels,
    pub(crate) size: (u32, u32),
    pub(crate) filter: crate::wgpu::pipelines::FilterKind,
    pub(crate) mask: Option<(GpuPixels, i32)>,
    pub(crate) t: i16,
    pub(crate) ta: i16,
}

pub(crate) struct ExactFrameDraw {
    pub(crate) src: GpuPixels,
    pub(crate) layer_a: i16,
    pub(crate) pixel_alpha: bool,
    pub(crate) mode_code: u8,
    pub(crate) t: i32,
    pub(crate) ta: i32,
    pub(crate) mask: Option<(GpuPixels, i32)>,
    pub(crate) linear_filter: bool,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) draw_w: f64,
    pub(crate) draw_h: f64,
    pub(crate) clip: (i32, i32, u32, u32),
}

impl SinkShared {
    pub(crate) fn compose(&mut self, spec: &GpuCompositePlan) -> Result<GpuPixels, Diag> {
        if self.exact.is_none() {
            return Err(Diag::recoverable("gpu.surface_sink.compose", Boundary::Platform)
                .with_detail("exact composition is disabled; the cpu composite runs"));
        }
        let (width, height) = (spec.size.width, spec.size.height);
        if width == 0 || height == 0 {
            return Err(Diag::recoverable("gpu.surface_sink.zero_size", Boundary::Platform)
                .with_detail("a zero-size composite keeps the cpu kernel"));
        }
        let out = self.acquire(width, height, "surface sink composite")?;
        self.clear_texture(&out, spec.clear)?;
        for layer in &spec.layers {
            if layer.width == 0 || layer.height == 0 {
                continue;
            }
            let (src_tex, src_w, src_h) = if let Some(rgba) = layer.solid {
                let id = self.gpu.ensure_solid_color(&self.ctx, rgba)?;
                let tex = self
                    .gpu
                    .shared(id, HoldKind::LiveSurface)
                    .ok_or_else(|| Diag::fatal("gpu.surface_sink.solid", Boundary::Platform))?;
                (tex, 1, 1)
            } else {
                let pixels = self.source_pixels_shared(&layer.source)?;
                let tex = self.any_input_texture(&layer.source, pixels.as_ref().map(|pixels| pixels.get()))?;
                if tex.width != layer.width || tex.height != layer.height {
                    return Err(Diag::recoverable("gpu.surface_sink.compose", Boundary::Platform)
                        .with_detail("a clipped or scaled layer keeps the cpu composite"));
                }
                (tex, layer.width, layer.height)
            };
            if self.exact.as_ref().is_some_and(|exact| exact.uniform_room() == 0) {
                self.submit();
                self.reset_uniform_ring();
            }
            let SinkShared {
                ctx, exact, encoder, ..
            } = self;
            let (Some(exact), Some(encoder)) = (exact.as_ref(), encoder.as_mut()) else {
                return Err(Diag::fatal("gpu.surface_sink.compose", Boundary::Platform)
                    .with_detail("the exact composer vanished mid-composite"));
            };
            exact.encode_draw(
                ctx,
                encoder,
                ExactDrawCall {
                    dst_tex: &out.texture,
                    dst_view: &out.view,
                    dst_key: out.id,
                    src_view: &src_tex.view,
                    src_key: src_tex.id,
                    mask_view: None,
                    mask_key: 0,
                    params: ExactGpuParams {
                        dst_w: width,
                        dst_h: height,
                        src_tex_w: src_w,
                        src_tex_h: src_h,
                        mask_tex_w: 0,
                        mask_tex_h: 0,
                        clip_x0: layer.dst_x as i32,
                        clip_y0: layer.dst_y as i32,
                        clip_w: layer.width,
                        clip_h: layer.height,
                        layer_a: i32::from(layer.layer_a),
                        mode_code: u32::from(layer.mode_code),
                        flags: if layer.pixel_alpha { 513 } else { 512 },
                        t: 0,
                        ta: 0,
                        pad0: 0,
                        left: layer.dst_x as f32,
                        top: layer.dst_y as f32,
                        dest_w: layer.width as f32,
                        dest_h: layer.height as f32,
                        uv0: 0.0,
                        uv1: 0.0,
                        uv2: 1.0,
                        uv3: 1.0,
                    },
                },
            );
        }
        for &(alpha_only, rgba, region) in &spec.paints {
            let full = (0, 0, i64::from(width) - 1, i64::from(height) - 1);
            self.paint_onto(&out, alpha_only, rgba, region.unwrap_or(full))?;
        }
        self.stats.executed = self.stats.executed.saturating_add(1);
        self.stats.composites = self.stats.composites.saturating_add(1);
        Ok(out)
    }

    pub(crate) fn frame_texture(
        &mut self,
        frame: &yu_gfx::CompositorFrame,
        texture: &yu_gfx::TextureRef,
        fill: Option<[u8; 4]>,
        offscreens: &HashMap<LayerId, GpuPixels>,
    ) -> Result<Option<GpuPixels>, Diag> {
        match texture {
            yu_gfx::TextureRef::Snapshot(id) => {
                let surface = frame.frozen_pixels.get(id).ok_or_else(|| {
                    Diag::recoverable("gpu.surface_sink.frame", Boundary::Platform)
                        .with_detail("the frozen frame lacks a snapshot it references")
                })?;
                let pixels = self.source_pixels_shared(surface)?;
                Ok(Some(self.any_input_texture(
                    surface,
                    pixels.as_ref().map(|pixels| pixels.get()),
                )?))
            }

            yu_gfx::TextureRef::SolidBlack1x1 => {
                let id = self
                    .gpu
                    .ensure_solid_color(&self.ctx, fill.unwrap_or(crate::core::texture::SOLID_BLACK_PX))?;
                Ok(self.gpu.shared(id, HoldKind::LiveSurface))
            }

            yu_gfx::TextureRef::Offscreen(id) => Ok(offscreens.get(id).map(|tex| tex.share())),

            yu_gfx::TextureRef::None => Ok(None),

            yu_gfx::TextureRef::Asset(_) | yu_gfx::TextureRef::Movie { .. } => {
                Err(Diag::recoverable("gpu.surface_sink.frame", Boundary::Platform)
                    .with_detail("the frozen frame still names a raw asset"))
            }
        }
    }

    pub(crate) fn exact_clip(out: &GpuPixels, x: f64, y: f64, draw_w: f64, draw_h: f64) -> (i32, i32, u32, u32) {
        let left = if draw_w < 0.0 { x + draw_w } else { x };
        let top = if draw_h < 0.0 { y + draw_h } else { y };
        let x0 = left.floor().max(0.0);
        let y0 = top.floor().max(0.0);
        let x1 = (left + draw_w.abs()).ceil().min(f64::from(out.width));
        let y1 = (top + draw_h.abs()).ceil().min(f64::from(out.height));
        let w = (x1 - x0).max(0.0).min(f64::from(u32::MAX));
        let h = (y1 - y0).max(0.0).min(f64::from(u32::MAX));
        (x0 as i32, y0 as i32, w as u32, h as u32)
    }

    pub(crate) fn exact_submit(&mut self, out: &GpuPixels, call: ExactFrameDraw) -> Result<(), Diag> {
        if self.exact.as_ref().is_some_and(|exact| exact.uniform_room() == 0) {
            self.submit();
            self.reset_uniform_ring();
        }
        let SinkShared {
            ctx, exact, encoder, ..
        } = self;
        let (Some(exact), encoder) = (exact.as_ref(), encoder) else {
            return Err(Diag::fatal("gpu.surface_sink.compose", Boundary::Platform)
                .with_detail("the exact composer vanished mid-frame"));
        };
        let encoder = encoder.get_or_insert_with(|| {
            ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu surface sink"),
            })
        });
        let params = ExactDrawParams {
            src_key: call.src.id,
            src_view: call.src.view.clone(),
            layer_a: call.layer_a,
            pixel_alpha: call.pixel_alpha,
            mode_code: call.mode_code,
            t: call.t,
            ta: call.ta,
            mask_tex_id: call.mask.as_ref().map(|(mask, _)| mask.id),
            mask_size: call.mask.as_ref().map_or((0, 0), |(mask, _)| (mask.width, mask.height)),
            mask_flags: call.mask.as_ref().map_or(0, |(_, flags)| *flags as u32),
            linear_filter: call.linear_filter,
            x: call.x,
            y: call.y,
            draw_w: call.draw_w,
            draw_h: call.draw_h,
            src_size: (call.src.width, call.src.height),
            uv: [0.0, 0.0, 1.0, 1.0],
            clip_x0: call.clip.0,
            clip_y0: call.clip.1,
            clip_w: call.clip.2,
            clip_h: call.clip.3,
        };
        if params.layer_a <= 0 || params.clip_w == 0 || params.clip_h == 0 {
            return Ok(());
        }
        let mask_view = call.mask.map(|(mask, _)| mask.view.clone());
        let gpu = exact_gpu_params(out.width, out.height, &params, mask_view.as_ref());
        exact.encode_draw(
            ctx,
            encoder,
            ExactDrawCall {
                dst_tex: &out.texture,
                dst_view: &out.view,
                dst_key: out.id,
                src_view: &call.src.view,
                src_key: call.src.id,
                mask_view: mask_view.as_ref(),
                mask_key: params.mask_tex_id.unwrap_or(0),
                params: gpu,
            },
        );
        Ok(())
    }

    pub(crate) fn frame_draw(&mut self, call: FrameDrawCall<'_>, out: &GpuPixels) -> Result<(), Diag> {
        let FrameDrawCall {
            layer,
            src,
            size,
            filter,
            mask,
            t,
            ta,
        } = call;
        if !layer.visible || layer.status != yu_gfx::LayerStatus::Executable || layer.alpha <= 0 {
            return Ok(());
        }
        let (width, height) = size;
        if width == 0 || height == 0 {
            return Ok(());
        }
        let (scale_x, scale_y) = layer.affine_scale();
        let (x, y) = (layer.transform.x, layer.transform.y);
        let (draw_w, draw_h) = (f64::from(width) * scale_x, f64::from(height) * scale_y);
        if draw_w == 0.0 || draw_h == 0.0 {
            return Ok(());
        }
        self.exact_submit(
            out,
            ExactFrameDraw {
                src,
                layer_a: layer.alpha,
                pixel_alpha: layer.alpha_aware,
                mode_code: layer.blend.code(),
                t: i32::from(t),
                ta: i32::from(ta),
                mask,
                linear_filter: filter == crate::wgpu::pipelines::FilterKind::Linear,
                x,
                y,
                draw_w,
                draw_h,
                clip: Self::exact_clip(out, x, y, draw_w, draw_h),
            },
        )
    }

    pub(crate) fn frame_draw_layer(
        &mut self,
        frame: &yu_gfx::CompositorFrame,
        layer: &yu_gfx::Layer,
        out: &GpuPixels,
        offscreens: &HashMap<LayerId, GpuPixels>,
    ) -> Result<(), Diag> {
        let Some(src) = self.frame_texture(frame, &layer.texture, layer.fill, offscreens)? else {
            return Ok(());
        };
        let (natural_w, natural_h) = (src.width, src.height);
        let size = layer
            .image_size()
            .map_or((natural_w, natural_h), |size| (size.width, size.height));
        let filter = crate::wgpu::frame::passes::pick_filter(frame, natural_w, natural_h, size.0, size.1);
        self.frame_draw(
            FrameDrawCall {
                layer,
                src,
                size,
                filter,
                mask: None,
                t: 0,
                ta: 0,
            },
            out,
        )
    }

    pub(crate) fn frame_draw_group(
        &mut self,
        frame: &yu_gfx::CompositorFrame,
        group: &yu_gfx::op::GroupDraw,
        out: &GpuPixels,
        offscreens: &HashMap<LayerId, GpuPixels>,
    ) -> Result<(), Diag> {
        let Some(src) = offscreens.get(&group.offscreen).map(|tex| tex.share()) else {
            return Ok(());
        };
        let size = (src.width, src.height);
        if size.0 == 0 || size.1 == 0 {
            return Ok(());
        }
        let filter = crate::wgpu::pipelines::FilterKind::from_mode(frame.filter.mag);
        self.frame_draw(
            FrameDrawCall {
                layer: &group.layer,
                src,
                size,
                filter,
                mask: None,
                t: 0,
                ta: 0,
            },
            out,
        )
    }

    pub(crate) fn frame_draw_transition(
        &mut self,
        frame: &yu_gfx::CompositorFrame,
        transition: &yu_gfx::TransitionDraw,
        out: &GpuPixels,
        offscreens: &HashMap<LayerId, GpuPixels>,
    ) -> Result<(), Diag> {
        let layer = &transition.layer;
        if !layer.visible {
            return Ok(());
        }
        let Some(to) = &transition.to else {
            return self.frame_draw_layer(frame, layer, out, offscreens);
        };
        let Some(from) = self.frame_texture(frame, &transition.from, None, offscreens)? else {
            return Ok(());
        };
        let mask_ref = transition.to_base.as_ref().unwrap_or(to);
        let Some(mask) = self.frame_texture(frame, mask_ref, None, offscreens)? else {
            return Ok(());
        };
        let size = layer
            .image_size()
            .map_or((from.width, from.height), |size| (size.width, size.height));
        let filter = crate::wgpu::frame::passes::pick_filter(frame, from.width, from.height, size.0, size.1);
        let flags = i32::from(transition.mask_transform.reverse)
            | (i32::from(transition.mask_transform.flip_h) << 1)
            | (i32::from(transition.mask_transform.flip_v) << 2);
        self.frame_draw(
            FrameDrawCall {
                layer,
                src: from,
                size,
                filter,
                mask: Some((mask, flags)),
                t: transition.t,
                ta: transition.ta,
            },
            out,
        )
    }

    pub(crate) fn render_frame_pass(
        &mut self,
        frame: &yu_gfx::CompositorFrame,
        pass: &yu_gfx::pass::Pass,
        out: &GpuPixels,
        offscreens: &HashMap<LayerId, GpuPixels>,
    ) -> Result<(), Diag> {
        for op in &pass.ops {
            match op {
                yu_gfx::Op::Layer(layer) => self.frame_draw_layer(frame, layer, out, offscreens)?,

                yu_gfx::Op::Group(group) => self.frame_draw_group(frame, group, out, offscreens)?,

                yu_gfx::Op::Transition(transition) => self.frame_draw_transition(frame, transition, out, offscreens)?,

                yu_gfx::Op::Mask(_) => {}
            }
        }
        Ok(())
    }

    pub(crate) fn compose_frame(
        &mut self,
        frame: &yu_gfx::CompositorFrame,
        target: &yu_gfx::pass::PassTarget,
    ) -> Result<GpuPixels, Diag> {
        if self.exact.is_none() {
            return Err(Diag::recoverable("gpu.surface_sink.compose", Boundary::Platform)
                .with_detail("exact composition is disabled; the cpu composite runs"));
        }
        let mut offscreens: HashMap<LayerId, GpuPixels> = HashMap::new();
        for pass in &frame.passes {
            let yu_gfx::pass::PassTarget::Offscreen(id) = &pass.target else {
                continue;
            };
            let (width, height) = crate::wgpu::frame::passes::group_surface_size(frame, id);
            if width == 0 || height == 0 {
                continue;
            }
            let out = self.acquire(width, height, "surface sink frame group")?;
            let clear = pass.clear.unwrap_or_else(|| yu_gfx::Clear::explicit([0; 4])).rgba;
            self.clear_texture(&out, clear)?;
            self.render_frame_pass(frame, pass, &out, &offscreens)?;
            offscreens.insert(id.clone(), out);
        }
        let (width, height) = match target {
            yu_gfx::pass::PassTarget::Screen => (frame.viewport.width, frame.viewport.height),

            yu_gfx::pass::PassTarget::Offscreen(id) => crate::wgpu::frame::passes::group_surface_size(frame, id),
        };
        if width == 0 || height == 0 {
            return Err(Diag::recoverable("gpu.surface_sink.zero_size", Boundary::Platform)
                .with_detail("a zero-size frame target keeps the cpu composite"));
        }
        let out = self.acquire(width, height, "surface sink frame")?;
        let clear = match target {
            yu_gfx::pass::PassTarget::Screen => frame.clear.rgba,

            yu_gfx::pass::PassTarget::Offscreen(_) => [0; 4],
        };
        self.clear_texture(&out, clear)?;
        let mut rendered = false;
        for pass in frame.passes.iter().filter(|pass| pass.target == *target) {
            self.render_frame_pass(frame, pass, &out, &offscreens)?;
            rendered = true;
        }
        if !rendered {
            return Err(Diag::recoverable("gpu.surface_sink.frame", Boundary::Platform)
                .with_detail("the frozen frame has no pass for the target"));
        }
        self.stats.executed = self.stats.executed.saturating_add(1);
        self.stats.composites = self.stats.composites.saturating_add(1);
        Ok(out)
    }

    pub(crate) fn stage_composed(&mut self, texture: GpuPixels, canvas: yu_gfx::SizeU32) -> Rc<FrozenSurface> {
        let surface = self.gpu_output(&texture, canvas, canvas);
        if let FrozenSurface::Asset(asset) = surface.as_ref() {
            self.resident.insert(
                asset.storage_identity(),
                ResidentTexture {
                    source: asset.weak_storage_handle(),
                    texture: texture.weak(),
                },
            );
        }
        self.stage_output(&surface, texture);
        surface
    }

    pub(crate) fn draw_fullscreen(
        &mut self,
        out: &GpuPixels,
        program: Program,
        bind: &wgpu::BindGroup,
    ) -> Result<(), Diag> {
        let pipeline = self
            .pipelines
            .render(RenderKey::Program(program))
            .ok_or_else(|| Diag::fatal("gpu.surface_sink.pipeline", Boundary::Platform))?;
        let SinkShared { ctx, encoder, .. } = self;
        let encoder = encoder.get_or_insert_with(|| {
            ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu surface sink"),
            })
        });
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: &out.view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            multiview_mask: None,
            label: Some("yu-backend-wgpu surface sink fullscreen"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind, &[]);
        pass.draw(0..3, 0..1);
        Ok(())
    }
}
