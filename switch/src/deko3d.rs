#![allow(clippy::undocumented_unsafe_blocks)]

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

use core::ffi::c_void;
use std::string::String;
use std::vec::Vec;

pub(crate) use adapter::Adapter;
use adapter::FEATURES;
use adapter::adapter_info;
use adapter::capabilities;
pub use buffer::Buffer;
pub use command::CommandBuffer;
pub use command::CommandEncoder;
pub use device::Device;
use ffi::DK_UNIFORM_BUF_MAX_SIZE;
use ffi::DkBlendFactor;
use ffi::DkBlendOp;
use ffi::DkCmdBuf;
use ffi::DkColorMask_RGBA;
use ffi::DkColorWriteState;
use ffi::DkCompareOp;
use ffi::DkCopyBuf;
use ffi::DkDepthStencilState;
use ffi::DkDevice;
use ffi::DkDsSource;
use ffi::DkFace;
use ffi::DkFilter;
use ffi::DkFrontFace;
use ffi::DkImageRect;
use ffi::DkMemBlock;
use ffi::DkMemBlockMaker;
use ffi::DkMipFilter;
use ffi::DkPolygonFlag_All;
use ffi::DkPolygonMode;
use ffi::DkResult;
use ffi::DkSampler;
use ffi::DkScissor;
use ffi::DkShader;
use ffi::DkStageFlag_Compute;
use ffi::DkStageFlag_GraphicsMask;
use ffi::DkStencilOp;
use ffi::DkViewport;
use ffi::DkVtxAttribSize;
use ffi::DkVtxAttribType;
use ffi::DkWrapMode;
use inline::dkBlendStateDefaults;
use inline::dkBlendStateSetFactors;
use inline::dkBlendStateSetOps;
use inline::dkCmdBufBindStorageBuffer;
use inline::dkCmdBufBindVtxBuffer;
use inline::dkCmdBufClearColorFloat;
use inline::dkCmdBufClearColorSint;
use inline::dkCmdBufClearColorUint;
use inline::dkColorStateDefaults;
use inline::dkColorStateSetBlendEnable;
use inline::dkColorWriteStateDefaults;
use inline::dkColorWriteStateSetMask;
use inline::dkDepthStencilStateDefaults;
use inline::dkImageViewDefaults;
use inline::dkMemBlockMakerDefaults;
use inline::dkMultisampleStateDefaults;
use inline::dkRasterizerStateDefaults;
use inline::dkSamplerDefaults;
use parking_lot::Mutex;
pub use pipeline::BindGroup;
pub use pipeline::BindGroupLayout;
pub use pipeline::ComputePipeline;
pub use pipeline::PipelineLayout;
pub use pipeline::RenderPipeline;
pub use pipeline::Sampler;
pub use pipeline::ShaderModule;
pub use queue::Fence;
pub use queue::Queue;
pub(crate) use shared::Shared;
pub use surface::Surface;
pub use texture::Texture;
pub use texture::TextureView;
use wgpu_hal as hal;
use wgpu_types as wgt;

use crate::deko3d::ffi::dkMemBlockCreate;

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

// External constraint: wgpu::Instance::from_hal registers A::VARIANT; wgpu has no deko3d Backend variant, so claim Gl.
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

// External constraint: wgpu-hal trait signatures include parameters that deko3d does not consume.
#[allow(unused_variables)]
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
            acquired_slot: Mutex::new(None),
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
