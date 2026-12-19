mod presenter;

use std::ptr::NonNull;

pub use presenter::GpuPresenter;
use raw_window_handle::AndroidDisplayHandle;
use raw_window_handle::AndroidNdkWindowHandle;
use raw_window_handle::DisplayHandle;
use raw_window_handle::HandleError;
use raw_window_handle::HasDisplayHandle;
use raw_window_handle::HasWindowHandle;
use raw_window_handle::RawDisplayHandle;
use raw_window_handle::RawWindowHandle;
use raw_window_handle::WindowHandle;
use yu_render::wgpu::DeviceOptions;
use yu_render::wgpu::GpuContext;

use crate::viewport::pointer_origin;

#[derive(Clone, Copy, Debug)]
pub struct PointerRectParams {
    pub output_w: u32,
    pub output_h: u32,
    pub game_w: u32,
    pub game_h: u32,
    pub cursor: (i64, i64),
    pub src_w: u32,
    pub src_h: u32,
    pub height: f32,
    pub hotspot: (f32, f32),
}

const SHADER: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../yu-render/src/wgpu/shaders/present.wgsl"
));

include!(concat!(env!("OUT_DIR"), "/pointer_meta.rs"));

const ARROW_PIXELS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/arrow.rgba"));
const HAND_PIXELS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/hand.rgba"));
const ARROW_BASE_HEIGHT: f32 = 26.0;
const HAND_BASE_HEIGHT: f32 = 30.0;

unsafe extern "C" {
    fn nwindowGetDefault() -> *mut core::ffi::c_void;
    fn nwindowGetDimensions(window: *mut core::ffi::c_void, width: *mut u32, height: *mut u32) -> i32;
}

struct NxWindow;

impl NxWindow {
    fn raw() -> Option<NonNull<core::ffi::c_void>> {
        NonNull::new(unsafe {
            // SAFETY: nwindowGetDefault returns the process singleton nwindow handle owned by libnx.
            nwindowGetDefault()
        })
    }

    fn size() -> (u32, u32) {
        let Some(window) = Self::raw() else {
            return (1280, 720);
        };
        let mut width = 1280;
        let mut height = 720;
        let result = unsafe {
            // SAFETY: window is a non-null live nwindow handle and width/height point to initialized stack storage.
            nwindowGetDimensions(window.as_ptr(), &mut width, &mut height)
        };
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
        Ok(unsafe {
            // SAFETY: the underlying libnx nwindow lives for the entire process lifetime.
            WindowHandle::borrow_raw(handle)
        })
    }
}

impl HasDisplayHandle for NxWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        let handle = RawDisplayHandle::Android(AndroidDisplayHandle::new());
        Ok(unsafe {
            // SAFETY: AndroidDisplayHandle carries no borrowed resources beyond the process display.
            DisplayHandle::borrow_raw(handle)
        })
    }
}

pub fn context() -> Result<GpuContext, String> {
    GpuContext::new(&DeviceOptions {
        backends: Some(wgpu::Backends::GL),
        ..Default::default()
    })
    .map_err(|error| format!("create wgpu context failed: {error}"))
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

fn pointer_texture(
    ctx: &GpuContext,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    label: &str,
    pixels: &[u8],
    size: (u32, u32),
    row_bytes: u32,
) -> (wgpu::Texture, wgpu::TextureView, wgpu::BindGroup) {
    let texture = ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        texture_binding_view_dimension: None,
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    ctx.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(row_bytes),
            rows_per_image: Some(size.1),
        },
        wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
    );
    let view = texture.create_view(&Default::default());
    let bind = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });
    (texture, view, bind)
}

pub fn pointer_rect(params: PointerRectParams) -> (f32, f32, f32, f32) {
    let PointerRectParams {
        output_w,
        output_h,
        game_w,
        game_h,
        cursor,
        src_w,
        src_h,
        height,
        hotspot,
    } = params;
    let width = height * src_w as f32 / src_h as f32;
    let scale = height / src_h as f32;
    let (origin_x, origin_y) = pointer_origin(output_w, output_h, game_w, game_h, cursor);
    let x = (origin_x - hotspot.0 * scale).clamp(0.0, (output_w as f32 - width).max(0.0));
    let y = (origin_y - hotspot.1 * scale).clamp(0.0, (output_h as f32 - height).max(0.0));
    (x, y, width, height)
}
