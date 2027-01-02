use std::rc::Rc;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_gfx::FrozenSurface;
use yu_gfx::surface::Paint;
use yu_gfx::surface::Texture;
use yu_gfx::surface::session::GpuSurface;

use crate::wgpu::frame::passes::BlitCmd;
use crate::wgpu::frame::passes::FramePlan;
use crate::wgpu::frame::passes::PaintCmd;
use crate::wgpu::frame::passes::PlannedPass;
use crate::wgpu::frame::passes::PlannedTarget;
use crate::wgpu::frame::passes::QuadRectU32;
use crate::wgpu::frame::passes::push_quad;
use crate::wgpu::pipelines::RenderKey;
use crate::wgpu::render::encode::CommandPassEncodeCtx;
use crate::wgpu::render::encode::encode_command_pass;
use crate::wgpu::surface_sink::shared::SinkShared;
use crate::wgpu::surfaces::GpuPixels;

pub(crate) fn clip_axis(start: i64, end: i64, limit: u32) -> (u32, u32) {
    let left = start.clamp(0, i64::from(limit));
    let right = end.saturating_add(1).clamp(0, i64::from(limit));
    (left as u32, (right - left).max(0) as u32)
}

impl SinkShared {
    pub(crate) fn paint(
        &mut self,
        source: &Rc<FrozenSurface>,
        pixels: Option<&Texture>,
        paint: Paint,
        region: (i64, i64, i64, i64),
        alpha_aware: Option<bool>,
    ) -> Result<GpuSurface, Diag> {
        let canvas = source.canvas();
        if canvas.width == 0 || canvas.height == 0 {
            return Err(Diag::recoverable("gpu.surface_sink.zero_size", Boundary::Platform)
                .with_detail("a zero-size canvas keeps the cpu kernel"));
        }
        let base = self.input_texture(source, pixels)?;
        let out = self.acquire(canvas.width, canvas.height, "surface sink paint")?;
        let x0 = region.0.max(0);
        let y0 = region.1.max(0);
        let x1 = region.2.min(i64::from(canvas.width) - 1);
        let y1 = region.3.min(i64::from(canvas.height) - 1);
        let mut plan = FramePlan::default();
        plan.textures.insert(out.id, out.texture.clone());
        plan.textures.insert(base.id, base.texture.clone());
        plan.views.insert(out.id, out.view.clone());
        let mut pass = PlannedPass {
            target: Some(PlannedTarget::Commands),
            ..PlannedPass::default()
        };
        pass.blits.push(BlitCmd {
            label: "surface sink base",
            source_id: base.id,
            dest_id: out.id,
            src_origin: (0, 0),
            dst_origin: (0, 0),
            width: canvas.width,
            height: canvas.height,
        });
        let mut vertices = None;
        if x1 >= x0 && y1 >= y0 {
            let (alpha_only, color) = match paint {
                Paint::Color(rgba) => (false, rgba.map(|v| f32::from(v) / 255.0)),
                Paint::Alpha(alpha) => (true, [0.0, 0.0, 0.0, f32::from(alpha) / 255.0]),
            };
            self.pipelines
                .ensure_render(&self.ctx, RenderKey::Paint { alpha_only })?;
            self.pipelines.ensure_paint_bind_group(&self.ctx, alpha_only, color)?;
            push_quad(
                &mut plan.vertices,
                canvas.width,
                canvas.height,
                QuadRectU32 {
                    x: f64::from(x0 as u32),
                    y: f64::from(y0 as u32),
                    width: (x1 - x0 + 1) as u32,
                    height: (y1 - y0 + 1) as u32,
                    alpha: 1.0,
                },
            );
            vertices = Some(self.write_vertices(bytemuck::cast_slice(&plan.vertices))?);
            let first_vertex = vertices.as_ref().map_or(0, |(_, first)| *first);
            pass.paints.push(PaintCmd {
                target_id: out.id,
                alpha_only,
                color: color.map(f32::to_bits),
                first_vertex,
            });
        }
        let SinkShared {
            ctx,
            pipelines,
            gpu,
            targets,
            encoder,
            ..
        } = self;
        let encoder = encoder.get_or_insert_with(|| {
            ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu surface sink"),
            })
        });
        encode_command_pass(
            &mut 0,
            &mut 0,
            pipelines,
            &pass,
            CommandPassEncodeCtx {
                encoder,
                plan: &plan,
                gpu,
                targets,
            },
            vertices.as_ref().map(|(buffer, _)| buffer),
        )?;
        self.stats.executed = self.stats.executed.saturating_add(1);
        let surface = self.gpu_output(&out, canvas, source.size());
        self.stage_output(&surface, out);
        Ok(GpuSurface { surface, alpha_aware })
    }

    pub(crate) fn resize(
        &mut self,
        source: &Rc<FrozenSurface>,
        pixels: Option<&Texture>,
        (x, y, x2, y2): (i64, i64, i64, i64),
    ) -> Result<GpuSurface, Diag> {
        let canvas = source.canvas();
        let (w, h) = (i64::from(canvas.width), i64::from(canvas.height));
        let (new_w, new_h) = (w + x + x2, h + y + y2);
        if w <= 0 || h <= 0 || new_w < 1 || new_h < 1 || new_w > 0x2000 || new_h > 0x2000 {
            return Err(Diag::recoverable("gpu.surface_sink.resize", Boundary::Platform)
                .with_detail("an out-of-range resize keeps the cpu kernel"));
        }
        let base = self.input_texture(source, pixels)?;
        let out = self.acquire(new_w as u32, new_h as u32, "surface sink resize")?;
        let mut plan = FramePlan::default();
        plan.textures.insert(out.id, out.texture.clone());
        plan.textures.insert(base.id, base.texture.clone());
        plan.views.insert(out.id, out.view.clone());
        let SinkShared {
            ctx,
            pipelines,
            gpu,
            targets,
            encoder,
            ..
        } = self;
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
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: 128.0 / 255.0,
                    g: 128.0 / 255.0,
                    b: 128.0 / 255.0,
                    a: 0.0,
                }),
                store: wgpu::StoreOp::Store,
            },
        })];
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            multiview_mask: None,
            label: Some("yu-backend-wgpu surface sink resize clear"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        }));
        let (sx0, sy0) = ((-x).max(0), (-y).max(0));
        let (dx0, dy0) = (x.max(0), y.max(0));
        let copy_w = (w - sx0).min(new_w - dx0);
        let copy_h = (h - sy0).min(new_h - dy0);
        if copy_w > 0 && copy_h > 0 {
            let pass = PlannedPass {
                target: Some(PlannedTarget::Commands),
                blits: vec![BlitCmd {
                    label: "surface sink resize",
                    source_id: base.id,
                    dest_id: out.id,
                    src_origin: (sx0 as u32, sy0 as u32),
                    dst_origin: (dx0 as u32, dy0 as u32),
                    width: copy_w as u32,
                    height: copy_h as u32,
                }],
                ..PlannedPass::default()
            };
            encode_command_pass(
                &mut 0,
                &mut 0,
                pipelines,
                &pass,
                CommandPassEncodeCtx {
                    encoder,
                    plan: &plan,
                    gpu,
                    targets,
                },
                None,
            )?;
        }
        self.stats.executed = self.stats.executed.saturating_add(1);
        let size = yu_gfx::SizeU32 {
            width: new_w as u32,
            height: new_h as u32,
        };
        let surface = self.gpu_output(&out, size, size);
        self.stage_output(&surface, out);
        Ok(GpuSurface {
            surface,
            alpha_aware: None,
        })
    }

    pub(crate) fn fill(
        &mut self,
        source: &Rc<FrozenSurface>,
        pixels: Option<&Texture>,
        rgba: [u8; 4],
    ) -> Result<GpuSurface, Diag> {
        let canvas = source.canvas();
        if canvas.width == 0 || canvas.height == 0 {
            return Err(Diag::recoverable("gpu.surface_sink.zero_size", Boundary::Platform)
                .with_detail("a zero-size fill keeps the cpu kernel"));
        }
        let _ = self.input_texture(source, pixels)?;
        let out = self.acquire(canvas.width, canvas.height, "surface sink fill")?;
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
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: f64::from(rgba[0]) / 255.0,
                    g: f64::from(rgba[1]) / 255.0,
                    b: f64::from(rgba[2]) / 255.0,
                    a: f64::from(rgba[3]) / 255.0,
                }),
                store: wgpu::StoreOp::Store,
            },
        })];
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            multiview_mask: None,
            label: Some("yu-backend-wgpu surface sink fill"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        }));
        self.stats.executed = self.stats.executed.saturating_add(1);
        let surface = self.gpu_output(&out, canvas, source.size());
        self.stage_output(&surface, out);
        Ok(GpuSurface {
            surface,
            alpha_aware: None,
        })
    }

    pub(crate) fn paint_onto(
        &mut self,
        out: &GpuPixels,
        alpha_only: bool,
        rgba: [u8; 4],
        region: (i64, i64, i64, i64),
    ) -> Result<(), Diag> {
        let (width, height) = (out.width, out.height);
        let (x, y, x2, y2) = region;
        let (x0, y0) = (x.max(0), y.max(0));
        let (x1, y1) = (x2.min(i64::from(width) - 1), y2.min(i64::from(height) - 1));
        if x1 < x0 || y1 < y0 {
            return Ok(());
        }
        let color = if alpha_only {
            [0.0, 0.0, 0.0, f32::from(rgba[3]) / 255.0]
        } else {
            rgba.map(|v| f32::from(v) / 255.0)
        };
        self.pipelines
            .ensure_render(&self.ctx, RenderKey::Paint { alpha_only })?;
        self.pipelines.ensure_paint_bind_group(&self.ctx, alpha_only, color)?;
        let mut plan = FramePlan::default();
        plan.textures.insert(out.id, out.texture.clone());
        plan.views.insert(out.id, out.view.clone());
        push_quad(
            &mut plan.vertices,
            width,
            height,
            QuadRectU32 {
                x: f64::from(x0 as u32),
                y: f64::from(y0 as u32),
                width: (x1 - x0 + 1) as u32,
                height: (y1 - y0 + 1) as u32,
                alpha: 1.0,
            },
        );
        let vertices = self.write_vertices(bytemuck::cast_slice(&plan.vertices))?;
        let first_vertex = vertices.1;
        let mut pass = PlannedPass {
            target: Some(PlannedTarget::Commands),
            ..PlannedPass::default()
        };
        pass.paints.push(PaintCmd {
            target_id: out.id,
            alpha_only,
            color: color.map(f32::to_bits),
            first_vertex,
        });
        let SinkShared {
            ctx,
            pipelines,
            gpu,
            targets,
            encoder,
            ..
        } = self;
        let encoder = encoder.get_or_insert_with(|| {
            ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu surface sink"),
            })
        });
        encode_command_pass(
            &mut 0,
            &mut 0,
            pipelines,
            &pass,
            CommandPassEncodeCtx {
                encoder,
                plan: &plan,
                gpu,
                targets,
            },
            Some(&vertices.0),
        )?;
        Ok(())
    }
}
