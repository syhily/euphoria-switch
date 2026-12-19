#![cfg(not(test))]
#![allow(unused_variables)]

use wgpu_hal as hal;
use wgpu_types as wgt;

macro_rules! impl_dyn_resource {
    ($($type:ty),*) => {
        $(
            impl wgpu_hal::DynResource for $type {
                fn as_any(&self) -> &dyn core::any::Any {
                    self
                }
                fn as_any_mut(&mut self) -> &mut dyn core::any::Any {
                    self
                }
            }
        )*
    };
}
use core::ffi::c_void;
use core::ops::Range;
use core::ptr;
use core::time::Duration;
use std::boxed::Box;
use std::string::String;
use std::sync::Arc;
use std::vec::Vec;

use hal::TlasInstance;
use parking_lot::Mutex;

mod adapter;
mod buffer;
mod command;
mod conv;
mod device;
#[allow(
    dead_code,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    unsafe_op_in_unsafe_fn,
    unused_qualifications,
    clippy::all
)]
pub mod ffi;
#[allow(non_snake_case, unsafe_op_in_unsafe_fn, unused_qualifications)]
pub mod inline;
mod pipeline;
mod queue;
mod shared;
mod stats;
mod surface;
mod texture;
pub(crate) use adapter::Adapter;
use adapter::FEATURES;
use adapter::adapter_info;
use adapter::capabilities;
pub use buffer::Buffer;
pub use command::CommandBuffer;
pub use command::CommandEncoder;
pub use device::Device;
use ffi::*;
use inline::*;
pub use pipeline::BindGroup;
pub use pipeline::BindGroupLayout;
pub use pipeline::ComputePipeline;
pub use pipeline::PipelineLayout;
pub use pipeline::RenderPipeline;
pub use pipeline::Sampler;
pub use pipeline::ShaderModule;
pub use queue::Fence;
pub use queue::Queue;
use shared::CodeMemory;
use shared::Descriptors;
pub(crate) use shared::FLUSH_ENTRIES;
use shared::Pending;
use shared::QueueState;
pub(crate) use shared::RING_BUDGET;
pub(crate) use shared::Shared;
pub use surface::Surface;
pub use texture::Texture;
pub use texture::TextureView;

#[cfg(target_os = "horizon")]
#[link(name = "nx")]
unsafe extern "C" {
    fn nwindowGetDefault() -> *mut c_void;
}

#[cfg(not(target_os = "horizon"))]
#[allow(non_snake_case)]
unsafe fn nwindowGetDefault() -> *mut c_void {
    core::ptr::null_mut()
}

const ZEROS_SIZE: u32 = 64 * 1024;

const COMMAND_MEMORY_SIZE: u32 = 256 * 1024;

const CODE_MEMORY_SIZE: u32 = 32 << 20;

const MAX_IMAGES: u32 = 8192;
const MAX_SAMPLERS: u32 = 2048;

const DRIVER_UBO_SIZE: u32 = 256;

pub(crate) fn align_up(value: u64, alignment: u64) -> u64 {
    (value + alignment - 1) & !(alignment - 1)
}

pub(crate) unsafe fn mem_block(device: DkDevice, size: u32, flags: u32) -> Option<DkMemBlock> {
    let mut maker = unsafe { core::mem::zeroed::<DkMemBlockMaker>() };
    unsafe { dkMemBlockMakerDefaults(&mut maker, device, size) };
    maker.flags = flags;
    stats::BLOCKS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    let mem_block = unsafe { dkMemBlockCreate(&maker) };
    (!mem_block.is_null()).then_some(mem_block)
}

unsafe extern "C" fn debug_callback(
    _user: *mut c_void,
    context: *const core::ffi::c_char,
    result: DkResult,
    message: *const core::ffi::c_char,
) {
    let text = |p: *const core::ffi::c_char| {
        if p.is_null() {
            String::new()
        } else {
            unsafe { core::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned()
        }
    };
    log::error!("deko3d {}: {:?} {}", text(context), result, text(message));
}

#[derive(Clone, Debug)]
pub struct Api;

#[derive(Debug)]
pub struct Instance;

#[cfg(target_os = "horizon")]
pub fn into_wgpu_instance(instance: Instance) -> wgpu::Instance {
    unsafe { wgpu::Instance::from_hal::<Api>(instance) }
}

#[derive(Debug)]
pub struct Resource;

type DeviceResult<T> = Result<T, hal::DeviceError>;

impl hal::Api for Api {
    const VARIANT: wgt::Backend = wgt::Backend::Gl;

    type Instance = Instance;
    type Surface = Surface;
    type Adapter = Adapter;
    type Device = Device;

    type Queue = Queue;
    type CommandEncoder = CommandEncoder;
    type CommandBuffer = CommandBuffer;

    type Buffer = Buffer;
    type Texture = Texture;
    type SurfaceTexture = Texture;
    type TextureView = TextureView;
    type Sampler = Sampler;
    type QuerySet = Resource;
    type Fence = Fence;
    type AccelerationStructure = Resource;
    type PipelineCache = Resource;
    type RayTracingPipeline = Resource;

    type BindGroupLayout = BindGroupLayout;
    type BindGroup = BindGroup;
    type PipelineLayout = PipelineLayout;
    type ShaderModule = ShaderModule;
    type RenderPipeline = RenderPipeline;
    type ComputePipeline = ComputePipeline;
}

impl_dyn_resource!(
    Adapter,
    BindGroup,
    BindGroupLayout,
    ComputePipeline,
    PipelineLayout,
    RenderPipeline,
    Sampler,
    ShaderModule,
    Buffer,
    CommandBuffer,
    CommandEncoder,
    Device,
    Fence,
    Instance,
    Queue,
    Resource,
    Surface,
    Texture,
    TextureView
);

impl hal::DynAccelerationStructure for Resource {}
impl hal::DynRayTracingPipeline for Resource {}
impl hal::DynBindGroup for BindGroup {}
impl hal::DynBindGroupLayout for BindGroupLayout {}
impl hal::DynBuffer for Buffer {}
impl hal::DynCommandBuffer for CommandBuffer {}
impl hal::DynFence for Fence {}
impl hal::DynPipelineCache for Resource {}
impl hal::DynPipelineLayout for PipelineLayout {}
impl hal::DynQuerySet for Resource {}
impl hal::DynRenderPipeline for RenderPipeline {}
impl hal::DynSampler for Sampler {}
impl hal::DynShaderModule for ShaderModule {}
impl hal::DynSurfaceTexture for Texture {}
impl hal::DynTexture for Texture {}
impl hal::DynTextureView for TextureView {}

impl core::borrow::Borrow<dyn hal::DynTexture> for Texture {
    fn borrow(&self) -> &dyn hal::DynTexture {
        self
    }
}

impl hal::Instance for Instance {
    type A = Api;

    unsafe fn init(desc: &hal::InstanceDescriptor) -> Result<Self, hal::InstanceError> {
        Ok(Instance)
    }

    unsafe fn create_surface(
        &self,
        _display_handle: raw_window_handle::RawDisplayHandle,
        window_handle: raw_window_handle::RawWindowHandle,
    ) -> Result<Surface, hal::InstanceError> {
        let window = match window_handle {
            raw_window_handle::RawWindowHandle::AndroidNdk(h) => h.a_native_window.as_ptr(),
            _ => unsafe { nwindowGetDefault() },
        };
        Ok(Surface {
            window,
            swapchain: Mutex::new(None),
        })
    }
    unsafe fn enumerate_adapters(&self, _surface_hint: Option<&Surface>) -> Vec<hal::ExposedAdapter<Api>> {
        vec![hal::ExposedAdapter {
            adapter: Adapter,
            info: adapter_info(),
            features: FEATURES,
            capabilities: capabilities(),
        }]
    }
}
