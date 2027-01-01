use std::rc::Rc;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_gfx::FrozenSurface;
use yu_gfx::surface::Texture;
use yu_gfx::surface::cgact_filter::CgactBlurKind;
use yu_gfx::surface::cgact_filter::CgactFilterOp;
use yu_gfx::surface::session::GpuSurface;
use yu_shader::plan::Program;

use crate::wgpu::pipelines::RenderKey;
use crate::wgpu::pipelines::ResampleBindGroupRequest;
use crate::wgpu::surface_sink::shared::SinkShared;

pub(crate) type TransformPass = ([i32; 4], [f32; 4], [u32; 4]);

pub(crate) fn transform_passes(op: &CgactFilterOp) -> Option<Vec<TransformPass>> {
    let blur = |mode: i32, radius: i64, alpha_aware: bool| {
        ([mode, radius as i32, 0, i32::from(alpha_aware)], [0.0; 4], [0; 4])
    };
    Some(match op {
        CgactFilterOp::Reverse => vec![([0, 0, 0, 0], [0.0; 4], [0; 4])],
        CgactFilterOp::Horizontal => vec![([1, 0, 0, 0], [0.0; 4], [0; 4])],
        CgactFilterOp::Vertical => vec![([2, 0, 0, 0], [0.0; 4], [0; 4])],
        CgactFilterOp::Meido(set) => vec![([3, *set as i32, 0, 0], [0.0; 4], [0; 4])],
        CgactFilterOp::Saido(set) => vec![([4, *set as i32, 0, 0], [0.0; 4], [0; 4])],
        CgactFilterOp::Akarusa(set) => vec![([5, *set as i32, 0, 0], [0.0; 4], [0; 4])],
        CgactFilterOp::Mono(set) => vec![([6, *set as i32, 0, 0], [0.0; 4], [0; 4])],
        CgactFilterOp::Sepia => vec![([7, 0, 0, 0], [0.0; 4], [0; 4])],
        CgactFilterOp::Mosaic(set) => vec![([8, *set as i32, 0, 0], [0.0; 4], [0; 4])],
        CgactFilterOp::Raster {
            sin_amp,
            cos_amp,
            phase,
        } => {
            let mode = match (sin_amp, cos_amp) {
                (0, _) => 17,
                (_, 0) => 16,
                _ => 18,
            };
            let amplitude = if *sin_amp == 0 { *cos_amp } else { *sin_amp };
            vec![([mode, amplitude as i32, *phase as i32, 0], [0.0; 4], [0; 4])]
        }
        CgactFilterOp::Blur { kind, set, alpha_aware } => {
            let radius = (*set).max(1);
            match kind {
                CgactBlurKind::HorizontalSliding => vec![blur(10, radius, *alpha_aware)],
                CgactBlurKind::VerticalSliding => vec![blur(11, radius, *alpha_aware)],
                CgactBlurKind::Box => vec![blur(10, radius, *alpha_aware), blur(11, radius, *alpha_aware)],
                CgactBlurKind::MultiScale => return None,
            }
        }
        CgactFilterOp::RectPaint(_)
        | CgactFilterOp::RectPaint2(_)
        | CgactFilterOp::RectPaint3(_)
        | CgactFilterOp::Trim(_) => return None,
    })
}

impl SinkShared {
    pub(crate) fn resample(
        &mut self,
        source: &Rc<FrozenSurface>,
        pixels: Option<&Texture>,
        dst: yu_gfx::SizeU32,
        map_mode: u32,
        map_axes: &[i32],
    ) -> Result<GpuSurface, Diag> {
        if dst.width == 0 || dst.height == 0 {
            return Err(Diag::recoverable("gpu.surface_sink.zero_size", Boundary::Platform)
                .with_detail("a zero-size scale keeps the cpu kernel"));
        }
        let base = self.input_texture(source, pixels)?;
        let out = self.acquire(dst.width, dst.height, "surface sink scale")?;
        self.pipelines
            .ensure_render(&self.ctx, RenderKey::Program(Program::Resample))?;
        self.resample_map_bytes = map_axes.len() * 4;
        let map = wgpu::util::DeviceExt::create_buffer_init(
            &self.ctx.device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("yu-backend-wgpu resample map"),
                contents: bytemuck::cast_slice(map_axes),
                usage: wgpu::BufferUsages::STORAGE,
            },
        );
        let bind = self.pipelines.create_resample_bind_group(
            &self.ctx,
            ResampleBindGroupRequest {
                view: &base.view,
                region: (0, 0, 0, 0),
                dst: (dst.width, dst.height),
                bilinear: false,
                map_mode,
                map: map.as_entire_binding(),
            },
        )?;
        let SinkShared { ctx, encoder, .. } = self;
        let encoder = encoder.get_or_insert_with(|| {
            ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu surface sink"),
            })
        });
        let pipeline = self
            .pipelines
            .render(RenderKey::Program(Program::Resample))
            .ok_or_else(|| Diag::fatal("gpu.surface_sink.pipeline", Boundary::Platform))?;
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
            label: Some("yu-backend-wgpu surface sink resample"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        self.stats.executed = self.stats.executed.saturating_add(1);
        let surface = self.gpu_output(&out, dst, dst);
        self.stage_output(&surface, out);
        Ok(GpuSurface {
            surface,
            alpha_aware: None,
        })
    }

    pub(crate) fn transform(
        &mut self,
        source: &Rc<FrozenSurface>,
        pixels: Option<&Texture>,
        passes: &[TransformPass],
    ) -> Result<GpuSurface, Diag> {
        let canvas = source.canvas();
        if canvas.width == 0 || canvas.height == 0 {
            return Err(Diag::recoverable("gpu.surface_sink.zero_size", Boundary::Platform)
                .with_detail("a zero-size filter keeps the cpu kernel"));
        }
        let base = self.input_texture(source, pixels)?;
        self.pipelines
            .ensure_render(&self.ctx, RenderKey::Program(Program::Transform))?;
        let mut current = base;
        let last = passes.len().saturating_sub(1);
        for (index, (params, m, n)) in passes.iter().enumerate() {
            let out = if index == last {
                self.acquire(canvas.width, canvas.height, "surface sink filter")?
            } else {
                self.acquire(canvas.width, canvas.height, "surface sink filter pass")?
            };
            let bind =
                self.pipelines
                    .create_transform_bind_group(&self.ctx, &current.view, *params, *m, *n, current.id)?;
            self.draw_fullscreen(&out, Program::Transform, &bind)?;
            current = out;
        }
        self.stats.executed = self.stats.executed.saturating_add(1);
        let surface = self.gpu_output(&current, canvas, source.size());
        self.stage_output(&surface, current);
        Ok(GpuSurface {
            surface,
            alpha_aware: None,
        })
    }

    pub(crate) fn geometry(
        &mut self,
        program: Program,
        bind: wgpu::BindGroup,
        size: yu_gfx::SizeU32,
    ) -> Result<GpuSurface, Diag> {
        if size.width == 0 || size.height == 0 {
            return Err(Diag::recoverable("gpu.surface_sink.zero_size", Boundary::Platform)
                .with_detail("a zero-size geometry result keeps the cpu kernel"));
        }
        let out = self.acquire(size.width, size.height, "surface sink geometry")?;
        self.pipelines.ensure_render(&self.ctx, RenderKey::Program(program))?;
        let SinkShared { pipelines, encoder, .. } = self;
        let encoder = encoder.get_or_insert_with(|| {
            self.ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu surface sink"),
            })
        });
        let pipeline = pipelines
            .render(RenderKey::Program(program))
            .ok_or_else(|| Diag::fatal("gpu.surface_sink.pipeline", Boundary::Platform))?;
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
            label: Some("yu-backend-wgpu surface sink geometry"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        self.stats.executed = self.stats.executed.saturating_add(1);
        let surface = self.gpu_output(&out, size, size);
        self.stage_output(&surface, out);
        Ok(GpuSurface {
            surface,
            alpha_aware: None,
        })
    }

    pub(crate) fn size4(
        &mut self,
        source: &Rc<FrozenSurface>,
        pixels: Option<&Texture>,
        size: yu_gfx::SizeU32,
        region: Option<[i32; 4]>,
        supersample: bool,
    ) -> Result<GpuSurface, Diag> {
        let canvas = source.canvas();
        let [left, top, right, bottom] = region.unwrap_or([0, 0, canvas.width as i32 - 1, canvas.height as i32 - 1]);
        let ratio = if supersample {
            1
        } else {
            let ratio = canvas.width / size.width.max(1);
            if ratio == 0 {
                return Err(Diag::recoverable("gpu.surface_sink.size4", Boundary::Platform)
                    .with_detail("an upscale keeps the cpu kernel"));
            }
            ratio as i32
        };
        let base = self.input_texture(source, pixels)?;
        let bind = self.pipelines.create_size4_bind_group(
            &self.ctx,
            &base.view,
            &crate::wgpu::pipelines::Size4Params {
                mode: if supersample {
                    2
                } else if ratio == 2 {
                    1
                } else {
                    0
                },
                ratio,
                left,
                top,
                dst_w: size.width as i32,
                dst_h: size.height as i32,
                region_w: right - left + 1,
                region_h: bottom - top + 1,
            },
            base.id,
        )?;
        self.geometry(Program::Size4, bind, size)
    }

    pub(crate) fn rotate(
        &mut self,
        source: &Rc<FrozenSurface>,
        pixels: Option<&Texture>,
        degrees: i64,
    ) -> Result<GpuSurface, Diag> {
        let canvas = source.canvas();
        let fixed = yu_gfx::surface::rotation::fixed_point(degrees, canvas.width, canvas.height).ok_or_else(|| {
            Diag::recoverable("gpu.surface_sink.rotate", Boundary::Platform).with_detail("unsupported rotation")
        })?;
        let base = self.input_texture(source, pixels)?;
        let bind = self
            .pipelines
            .create_rotate_bind_group(&self.ctx, &base.view, &fixed, base.id)?;
        self.geometry(Program::Rotate, bind, canvas)
    }
}
