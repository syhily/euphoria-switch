use std::ptr::NonNull;

use raw_window_handle::{
    AndroidDisplayHandle, AndroidNdkWindowHandle, DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle,
    RawDisplayHandle, RawWindowHandle, WindowHandle,
};
use yu_engine::engine::Engine;
use yu_render::wgpu::{DeviceOptions, GpuContext};

use crate::viewport::{fit_viewport, pointer_origin};

const SHADER: &str = r#"
struct VertexOut {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOut {
    var out: VertexOut;
    let x = f32((index << 1u) & 2u);
    let y = f32(index & 2u);
    out.position = vec4f(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
    out.uv = vec2f(x, 1.0 - y);
    return out;
}

@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var image_sampler: sampler;

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4f {
    return textureSampleLevel(image, image_sampler, in.uv, 0.0);
}
"#;

const POINTER_TEX: usize = 32;
const POINTER_ROW_BYTES: usize = 256;
const POINTER_BASE_SIZE: f32 = 26.0;

unsafe extern "C" {
    fn nwindowGetDefault() -> *mut core::ffi::c_void;
    fn nwindowGetDimensions(window: *mut core::ffi::c_void, width: *mut u32, height: *mut u32) -> i32;
}

struct NxWindow;

impl NxWindow {
    fn raw() -> Option<NonNull<core::ffi::c_void>> {
        NonNull::new(unsafe { nwindowGetDefault() })
    }

    fn size() -> (u32, u32) {
        let Some(window) = Self::raw() else {
            return (1280, 720);
        };
        let mut width = 1280;
        let mut height = 720;
        let result = unsafe { nwindowGetDimensions(window.as_ptr(), &mut width, &mut height) };
        if result == 0 {
            (width.max(1), height.max(1))
        } else {
            (1280, 720)
        }
    }
}

impl HasWindowHandle for NxWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let window = Self::raw().ok_or(HandleError::Unavailable)?;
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
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    screen_pipeline: wgpu::RenderPipeline,
    pointer_pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    screen_view: Option<wgpu::TextureView>,
    screen_bind: Option<wgpu::BindGroup>,
    bound_screen: Option<u64>,
    _pointer: wgpu::Texture,
    _pointer_view: wgpu::TextureView,
    pointer_bind: wgpu::BindGroup,
}

pub fn context() -> Result<GpuContext, String> {
    GpuContext::new(&DeviceOptions {
        backends: Some(wgpu::Backends::GL),
        ..Default::default()
    })
    .map_err(|error| format!("create wgpu context failed: {error}"))
}

impl GpuPresenter {
    pub fn new(ctx: &GpuContext) -> Result<Self, String> {
        let surface = ctx
            .instance
            .create_surface(NxWindow)
            .map_err(|error| format!("create Switch surface failed: {error}"))?;
        let capabilities = surface.get_capabilities(&ctx.adapter);
        let format = capabilities
            .formats
            .iter()
            .copied()
            .find(|format| {
                matches!(
                    format,
                    wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
                )
            })
            .or_else(|| capabilities.formats.first().copied())
            .ok_or_else(|| "Switch surface has no supported formats".to_string())?;
        let present_mode = if capabilities.present_modes.contains(&wgpu::PresentMode::Immediate) {
            wgpu::PresentMode::Immediate
        } else if capabilities.present_modes.contains(&wgpu::PresentMode::AutoNoVsync) {
            wgpu::PresentMode::AutoNoVsync
        } else {
            wgpu::PresentMode::Fifo
        };
        let (width, height) = NxWindow::size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode,
            color_space: wgpu::SurfaceColorSpace::Auto,
            desired_maximum_frame_latency: 1,
            alpha_mode: capabilities
                .alpha_modes
                .iter()
                .copied()
                .find(|mode| *mode == wgpu::CompositeAlphaMode::Opaque)
                .or_else(|| capabilities.alpha_modes.first().copied())
                .unwrap_or(wgpu::CompositeAlphaMode::Opaque),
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
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Switch present shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let screen_pipeline = present_pipeline(
            &ctx.device,
            &pipeline_layout,
            &shader,
            format,
            wgpu::BlendState::REPLACE,
            "Switch screen pipeline",
        );
        let pointer_pipeline = present_pipeline(
            &ctx.device,
            &pipeline_layout,
            &shader,
            format,
            wgpu::BlendState::ALPHA_BLENDING,
            "Switch pointer pipeline",
        );
        let pointer = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Switch pointer"),
            texture_binding_view_dimension: None,
            size: wgpu::Extent3d {
                width: POINTER_TEX as u32,
                height: POINTER_TEX as u32,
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
        let mut padded = [0u8; POINTER_TEX * POINTER_ROW_BYTES];
        for (row, source) in pixels.chunks_exact(POINTER_TEX * 4).enumerate() {
            padded[row * POINTER_ROW_BYTES..row * POINTER_ROW_BYTES + source.len()].copy_from_slice(source);
        }
        ctx.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &pointer,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &padded,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(POINTER_ROW_BYTES as u32),
                rows_per_image: Some(POINTER_TEX as u32),
            },
            wgpu::Extent3d {
                width: POINTER_TEX as u32,
                height: POINTER_TEX as u32,
                depth_or_array_layers: 1,
            },
        );
        let sampler = ctx.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Switch present sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let pointer_view = pointer.create_view(&Default::default());
        let pointer_bind = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Switch pointer bind group"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&pointer_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        Ok(Self {
            surface,
            device: ctx.device.clone(),
            queue: ctx.queue.clone(),
            config,
            screen_pipeline,
            pointer_pipeline,
            layout,
            sampler,
            screen_view: None,
            screen_bind: None,
            bound_screen: None,
            _pointer: pointer,
            _pointer_view: pointer_view,
            pointer_bind,
        })
    }

    pub fn requires_frame_pacing(&self) -> bool {
        self.config.present_mode != wgpu::PresentMode::Fifo
    }

    pub fn present(&mut self, engine: &Engine, cursor: (i64, i64)) -> Result<(), String> {
        let renderer = engine
            .wgpu_renderer()
            .ok_or_else(|| "wgpu renderer is unavailable".to_string())?;
        let (screen_id, width, height, texture) = renderer
            .screen_target()
            .ok_or_else(|| "screen texture is unavailable".to_string())?;
        let size = NxWindow::size();
        if size != (self.config.width, self.config.height) {
            self.config.width = size.0;
            self.config.height = size.1;
            self.surface.configure(&self.device, &self.config);
        }
        if self.bound_screen != Some(screen_id) || self.screen_bind.is_none() {
            let view = texture.create_view(&Default::default());
            self.screen_bind = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Switch screen bind group"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            }));
            self.screen_view = Some(view);
            self.bound_screen = Some(screen_id);
        }
        use wgpu::CurrentSurfaceTexture;
        let frame = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(frame) | CurrentSurfaceTexture::Suboptimal(frame) => frame,
            CurrentSurfaceTexture::Outdated | CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                match self.surface.get_current_texture() {
                    CurrentSurfaceTexture::Success(frame) | CurrentSurfaceTexture::Suboptimal(frame) => frame,
                    CurrentSurfaceTexture::Timeout => return Ok(()),
                    other => return Err(format!("reacquire Switch frame failed: {other:?}")),
                }
            }
            CurrentSurfaceTexture::Timeout => return Ok(()),
            other => return Err(format!("acquire Switch frame failed: {other:?}")),
        };
        let target = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Switch present encoder"),
        });
        let viewport = fit_viewport(self.config.width, self.config.height, width.max(1), height.max(1));
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Switch present pass"),
                multiview_mask: None,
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
            pass.set_pipeline(&self.screen_pipeline);
            if let Some(screen) = &self.screen_bind {
                pass.set_bind_group(0, screen, &[]);
                pass.set_viewport(viewport.0, viewport.1, viewport.2, viewport.3, 0.0, 1.0);
                pass.draw(0..3, 0..1);
            }
            let pointer_size = (self.config.height as f32 * POINTER_BASE_SIZE / 720.0).clamp(20.0, 30.0);
            let (x, y) = pointer_origin(self.config.width, self.config.height, width, height, cursor);
            pass.set_pipeline(&self.pointer_pipeline);
            pass.set_bind_group(0, &self.pointer_bind, &[]);
            pass.set_viewport(x, y, pointer_size, pointer_size, 0.0, 1.0);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
        Ok(())
    }
}

fn present_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    blend: wgpu::BlendState,
    label: &str,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn pointer_rgba() -> [u8; POINTER_TEX * POINTER_TEX * 4] {
    const POINTS: [(f32, f32); 7] = [
        (2.0, 2.0),
        (2.0, 25.5),
        (8.5, 18.5),
        (12.5, 28.5),
        (17.5, 26.5),
        (13.5, 16.0),
        (23.5, 15.0),
    ];
    let mut pixels = [0; POINTER_TEX * POINTER_TEX * 4];
    for y in 0..POINTER_TEX {
        for x in 0..POINTER_TEX {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let distance = pointer_signed_distance(px, py, &POINTS);
            let alpha = smoothstep(-0.6, 0.6, distance);
            let fill = smoothstep(0.9, 1.9, distance);
            let shadow_distance = pointer_signed_distance(px - 1.0, py - 1.0, &POINTS);
            let shadow_alpha = smoothstep(-0.6, 0.6, shadow_distance) * 0.30;
            let outline = [22.0, 26.0, 34.0];
            let body = [246.0, 248.0, 252.0];
            let color = [
                outline[0] + (body[0] - outline[0]) * fill,
                outline[1] + (body[1] - outline[1]) * fill,
                outline[2] + (body[2] - outline[2]) * fill,
            ];
            let index = (y * POINTER_TEX + x) * 4;
            pixels[index..index + 4].copy_from_slice(&composite_pointer(color, alpha, shadow_alpha));
        }
    }
    pixels
}

fn composite_pointer(color: [f32; 3], alpha: f32, shadow_alpha: f32) -> [u8; 4] {
    let out_alpha = alpha + shadow_alpha * (1.0 - alpha);
    if out_alpha <= 0.0 {
        return [0, 0, 0, 0];
    }
    let mut rgba = [0u8; 4];
    for channel in 0..3 {
        rgba[channel] = (color[channel] * alpha / out_alpha).clamp(0.0, 255.0).round() as u8;
    }
    rgba[3] = (out_alpha * 255.0).clamp(0.0, 255.0).round() as u8;
    rgba
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn pointer_signed_distance(px: f32, py: f32, points: &[(f32, f32)]) -> f32 {
    let mut inside = false;
    let mut nearest = f32::MAX;
    for i in 0..points.len() {
        let (ax, ay) = points[i];
        let (bx, by) = points[(i + 1) % points.len()];
        if (ay > py) != (by > py) && px < (bx - ax) * (py - ay) / (by - ay) + ax {
            inside = !inside;
        }
        nearest = nearest.min(segment_distance(px, py, ax, ay, bx, by));
    }
    if inside {
        nearest
    } else {
        -nearest
    }
}

fn segment_distance(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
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
    ex.hypot(ey)
}
