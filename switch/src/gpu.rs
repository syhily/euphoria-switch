use std::ptr::NonNull;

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

pub(crate) use crate::cursor_baked::ARROW_HOTSPOT_X;
pub(crate) use crate::cursor_baked::ARROW_HOTSPOT_Y;
pub(crate) use crate::cursor_baked::ARROW_ROW_BYTES;
pub(crate) use crate::cursor_baked::ARROW_SRC_H;
pub(crate) use crate::cursor_baked::ARROW_SRC_W;
pub(crate) use crate::cursor_baked::HAND_HOTSPOT_X;
pub(crate) use crate::cursor_baked::HAND_HOTSPOT_Y;
pub(crate) use crate::cursor_baked::HAND_ROW_BYTES;
pub(crate) use crate::cursor_baked::HAND_SRC_H;
pub(crate) use crate::cursor_baked::HAND_SRC_W;

pub(crate) const ARROW_BASE_HEIGHT: f32 = crate::cursor_overlay::SWITCH_ARROW_BASE_HEIGHT;
pub(crate) const HAND_BASE_HEIGHT: f32 = crate::cursor_overlay::SWITCH_HAND_BASE_HEIGHT;

const _: () = assert!(ARROW_SRC_W == yu_host::ARROW_SRC_W);
const _: () = assert!(ARROW_SRC_H == yu_host::ARROW_SRC_H);
const _: () = assert!(HAND_SRC_W == yu_host::HAND_SRC_W);
const _: () = assert!(HAND_SRC_H == yu_host::HAND_SRC_H);
pub(crate) const SHADER: &str = include_str!("../../crates/yu-render/src/wgpu/shaders/present.wgsl");
const ARROW_PIXELS_RAW: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/arrow.rgba"));
const HAND_PIXELS_RAW: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/hand.rgba"));
pub(crate) const ARROW_PIXELS: &[u8] = ARROW_PIXELS_RAW;
pub(crate) const HAND_PIXELS: &[u8] = HAND_PIXELS_RAW;

unsafe extern "C" {
    fn nwindowGetDefault() -> *mut core::ffi::c_void;
    fn nwindowGetDimensions(window: *mut core::ffi::c_void, width: *mut u32, height: *mut u32) -> i32;
}

pub(crate) struct NxWindow;

impl NxWindow {
    fn raw() -> Option<NonNull<core::ffi::c_void>> {
        NonNull::new(unsafe {
            // SAFETY: nwindowGetDefault returns the process singleton nwindow handle owned by libnx.
            nwindowGetDefault()
        })
    }

    pub(crate) fn size() -> (u32, u32) {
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
        instance: Some(crate::deko3d::into_wgpu_instance(crate::deko3d::Instance)),
        error_file: Some(crate::SWITCH_ERROR_FILE.into()),
        ..Default::default()
    })
    .map_err(|error| format!("create wgpu context failed: {error}"))
}

pub(crate) fn present_pipeline(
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

pub(crate) fn pointer_texture(
    ctx: &GpuContext,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    label: &str,
    pixels: &[u8],
    size: (u32, u32),
    row_bytes: u32,
) -> (wgpu::Texture, wgpu::TextureView, wgpu::BindGroup) {
    assert!(
        crate::cursor_overlay::cursor_upload_rows_in_bounds(pixels.len(), row_bytes, size.0, size.1),
        "{label}: cursor buffer of {} bytes cannot supply {} rows of {} bytes at stride {row_bytes}",
        pixels.len(),
        size.1,
        size.0 * 4
    );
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
