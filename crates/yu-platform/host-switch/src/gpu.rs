use std::ptr::NonNull;

use raw_window_handle::{
    AndroidDisplayHandle, AndroidNdkWindowHandle, DisplayHandle, HandleError, HasDisplayHandle,
    HasWindowHandle, RawDisplayHandle, RawWindowHandle, WindowHandle,
};
use yu_engine::engine::Engine;

const SHADER: &str = r#"
struct VertexOut {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOut {
    var positions = array<vec2f, 3>(
        vec2f(-1.0, -1.0),
        vec2f(3.0, -1.0),
        vec2f(-1.0, 3.0)
    );
    var out: VertexOut;
    let position = positions[index];
    out.position = vec4f(position, 0.0, 1.0);
    out.uv = (position + vec2f(1.0)) * 0.5;
    return out;
}

@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var image_sampler: sampler;

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4f {
    return textureSample(image, image_sampler, in.uv);
}
"#;

struct NxWindow;

impl HasWindowHandle for NxWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        unsafe extern "C" {
            fn nwindowGetDefault() -> *mut core::ffi::c_void;
        }
        let window = NonNull::new(unsafe { nwindowGetDefault() }).ok_or(HandleError::Unavailable)?;
        let handle = RawWindowHandle::AndroidNdk(AndroidNdkWindowHandle::new(window));
        Ok(unsafe { WindowHandle::borrow_raw(handle) })
    }
}

impl HasDisplayHandle for NxWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        let handle = RawDisplayHandle::Android(AndroidDisplayHandle::new());
        Ok(unsafe { DisplayHandle::borrow_raw(handle) })
    }
}

pub struct GpuPresenter {
    surface: wgpu::Surface<'static>,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    pointer: wgpu::Texture,
    pointer_bind: wgpu::BindGroup,
}

impl GpuPresenter {
    pub fn new(engine: &Engine) -> Result<Self, String> {
        let renderer = engine
            .wgpu_renderer()
            .ok_or_else(|| "wgpu renderer is unavailable".to_string())?;
        let ctx = renderer.context();
        let surface = unsafe { ctx.instance.create_surface(NxWindow) }
            .map_err(|error| format!("create Switch surface failed: {error}"))?;
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: wgpu::TextureFormat::Rgba8Unorm,
            width: 1280,
            height: 720,
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 1,
            alpha_mode: wgpu::CompositeAlphaMode::Opaque,
            view_formats: vec![],
        };
        surface.configure(&ctx.device, &config);
        let layout = ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Switch present layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Switch present pipeline layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Switch present shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline = ctx.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Switch present pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview: None,
            cache: None,
        });
        let pointer = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Switch pointer"),
            size: wgpu::Extent3d {
                width: 24,
                height: 24,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let pixels = pointer_rgba();
        ctx.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &pointer,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(24 * 4),
                rows_per_image: Some(24),
            },
            wgpu::Extent3d {
                width: 24,
                height: 24,
                depth_or_array_layers: 1,
            },
        );
        let sampler = ctx.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Switch present sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let pointer_bind = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Switch pointer bind group"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&pointer.create_view(&Default::default())),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        Ok(Self {
            surface,
            pipeline,
            layout,
            pointer,
            pointer_bind,
        })
    }

    pub fn present(&mut self, engine: &Engine, cursor: (i64, i64)) -> Result<(), String> {
        let renderer = engine
            .wgpu_renderer()
            .ok_or_else(|| "wgpu renderer is unavailable".to_string())?;
        let (_, _, _, texture) = renderer
            .screen_target()
            .ok_or_else(|| "screen texture is unavailable".to_string())?;
        let frame = self
            .surface
            .get_current_texture()
            .map_err(|error| format!("acquire Switch frame failed: {error}"))?;
        let target = frame.texture.create_view(&Default::default());
        let screen = renderer.context().device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Switch screen bind group"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&renderer.context().device.create_sampler(&Default::default())),
                },
            ],
        });
        let mut encoder = renderer
            .context()
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Switch present encoder"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Switch present pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &screen, &[]);
            pass.set_viewport(160.0, 0.0, 960.0, 720.0, 0.0, 1.0);
            pass.draw(0..3, 0..1);
            let x = (160.0 + cursor.0 as f32 * 960.0 / 1023.0).clamp(0.0, 1240.0);
            let y = (cursor.1 as f32 * 720.0 / 767.0).clamp(0.0, 680.0);
            pass.set_bind_group(0, &self.pointer_bind, &[]);
            pass.set_viewport(x, y, 40.0, 40.0, 0.0, 1.0);
            pass.draw(0..3, 0..1);
        }
        renderer.context().queue.submit([encoder.finish()]);
        frame.present();
        Ok(())
    }
}

fn pointer_rgba() -> [u8; 24 * 24 * 4] {
    const POINTS: [(f32, f32); 7] = [
        (1.0, 1.0),
        (1.0, 20.0),
        (7.0, 16.0),
        (11.0, 23.0),
        (15.0, 21.0),
        (11.0, 13.0),
        (19.0, 12.0),
    ];
    let mut pixels = [0; 24 * 24 * 4];
    for y in 0..24 {
        for x in 0..24 {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let mut inside = false;
            let mut edge = 10000.0f32;
            for i in 0..POINTS.len() {
                let j = (i + POINTS.len() - 1) % POINTS.len();
                let (ax, ay) = POINTS[j];
                let (bx, by) = POINTS[i];
                if (ay > py) != (by > py) && px < (bx - ax) * (py - ay) / (by - ay) + ax {
                    inside = !inside;
                }
                edge = edge.min(edge_distance2(px, py, ax, ay, bx, by));
            }
            if !inside && edge > 1.0 {
                continue;
            }
            let index = (y * 24 + x) * 4;
            let shade = if edge <= 1.0 { 24 } else { 248 };
            pixels[index] = shade;
            pixels[index + 1] = shade;
            pixels[index + 2] = shade;
            pixels[index + 3] = 255;
        }
    }
    pixels
}

fn edge_distance2(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let dx = bx - ax;
    let dy = by - ay;
    let length2 = dx * dx + dy * dy;
    let t = if length2 > 0.0 {
        ((px - ax) * dx + (py - ay) * dy) / length2
    } else {
        0.0
    }
    .clamp(0.0, 1.0);
    let ex = px - (ax + t * dx);
    let ey = py - (ay + t * dy);
    ex * ex + ey * ey
}
