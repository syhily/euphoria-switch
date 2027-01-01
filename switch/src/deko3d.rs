mod adapter;
mod allocator;
mod buffer;
mod command;
pub mod conv;
mod device;
pub mod dksh;
pub mod ffi;
mod memory;
mod open_plan;
mod pipeline;
mod queue;
mod recording;
pub mod ring;
mod shared;
pub mod slots;
mod surface;
mod texture;

use core::ffi::c_void;
use std::string::String;
use std::vec::Vec;

pub(crate) use adapter::Adapter;
use adapter::FEATURES;
use adapter::adapter_info;
use adapter::capabilities;
#[cfg(target_os = "horizon")]
pub(crate) use adapter::limits as device_limits;
pub use buffer::Buffer;
pub use command::CommandEncoder;
pub use device::Device;
use ffi::DK_UNIFORM_BUF_MAX_SIZE;
use ffi::DkBlendFactor;
use ffi::DkBlendOp;
use ffi::DkCmdBuf;
use ffi::DkCompareOp;
use ffi::DkCopyBuf;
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
use ffi::DkStencilOp;
use ffi::DkVtxAttribSize;
use ffi::DkVtxAttribType;
use ffi::DkWrapMode;
pub use memory::BlockBucket;
pub use memory::BufferUse;
pub use memory::MemoryStats;
pub use memory::block_histogram;
pub use memory::memory_stats;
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
pub use recording::CommandBuffer;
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
const ZEROS_SIZE: u32 = 64 * 1024;
pub const CODE_MEMORY_SIZE: u32 = 512 * 1024;
const MAX_IMAGES: u32 = 8192;
const MAX_SAMPLERS: u32 = 2048;
const DRIVER_UBO_SIZE: u32 = 256;
pub(crate) fn align_up(value: u64, alignment: u64) -> u64 {
    (value + alignment - 1) & !(alignment - 1)
}
pub(crate) unsafe fn mem_block(device: DkDevice, size: u32, flags: u32) -> Option<DkMemBlock> {
    // SAFETY: The caller supplies a live device, an aligned size and matching access flags.
    unsafe { mem_block_of(device, size, flags, memory::classify(flags)) }
}
pub(crate) unsafe fn mem_block_of(
    device: DkDevice,
    size: u32,
    flags: u32,
    kind: memory::BlockKind,
) -> Option<DkMemBlock> {
    // SAFETY: The caller supplies a live device and an aligned size with matching access flags.
    unsafe { mem_block_for_buffer(device, size, flags, kind, None) }
}
pub(crate) unsafe fn mem_block_for_buffer(
    device: DkDevice,
    size: u32,
    flags: u32,
    kind: memory::BlockKind,
    buffer: Option<memory::BufferUse>,
) -> Option<DkMemBlock> {
    let mut maker = DkMemBlockMaker::defaults(device, size);
    maker.flags = flags;
    // SAFETY: The caller supplies a live device and an aligned size with matching access flags.
    let mem_block = unsafe { dkMemBlockCreate(&maker) };
    if mem_block.is_null() {
        return None;
    }
    memory::note_created(mem_block, size, flags, kind, buffer);
    Some(mem_block)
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
            // SAFETY: The deko3d debug callback provides null or a NUL-terminated string valid for the call.
            unsafe { core::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned()
        }
    };
    let detail = format!("deko3d {}: {:?} {}", text(context), result, text(message));
    #[cfg(target_os = "horizon")]
    crate::scene::checkpoint(&detail);
    log::error!("{detail}");
}
#[derive(Clone, Debug)]
pub struct Api;
#[derive(Debug)]
pub struct Instance(ShaderStore);
impl Instance {
    #[cfg(target_os = "horizon")]
    pub(crate) fn embedded() -> Self {
        Self(ShaderStore::embedded())
    }

    #[cfg(not(target_os = "horizon"))]
    pub fn with_shaders(stages: impl IntoIterator<Item = (String, Vec<u8>)>) -> Self {
        Self(ShaderStore::new(stages))
    }

    pub fn into_wgpu(self) -> wgpu::Instance {
        // SAFETY: Api registers its own GL slot in a fresh instance with the same HAL types for every resource.
        unsafe { wgpu::Instance::from_hal::<Api>(self) }
    }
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

use std::collections::BTreeMap;
use std::sync::Arc;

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
        Ok(Instance(ShaderStore::default()))
    }

    unsafe fn create_surface(
        &self,
        _display_handle: raw_window_handle::RawDisplayHandle,
        window_handle: raw_window_handle::RawWindowHandle,
    ) -> Result<Surface, hal::InstanceError> {
        let window = match window_handle {
            raw_window_handle::RawWindowHandle::AndroidNdk(handle) => handle.a_native_window.as_ptr(),
            _ => core::ptr::null_mut(),
        };
        Ok(Surface {
            window,
            swapchain: Mutex::new(None),
            acquired_slot: Mutex::new(None),
        })
    }
    unsafe fn enumerate_adapters(&self, _surface_hint: Option<&Surface>) -> Vec<hal::ExposedAdapter<Api>> {
        vec![hal::ExposedAdapter {
            adapter: Adapter(self.0.clone()),
            info: adapter_info(),
            features: FEATURES,
            capabilities: capabilities(),
        }]
    }
}
#[derive(Clone, Debug, Default)]
pub(crate) struct ShaderStore(Arc<BTreeMap<String, Vec<u8>>>);
impl ShaderStore {
    pub(crate) fn new(stages: impl IntoIterator<Item = (String, Vec<u8>)>) -> Self {
        Self(Arc::new(stages.into_iter().collect()))
    }

    pub(crate) fn get(&self, key: &str) -> Option<&[u8]> {
        self.0.get(key).map(Vec::as_slice)
    }

    #[cfg(target_os = "horizon")]
    pub(crate) fn embedded() -> Self {
        let pack: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/shader_pack.rs"));
        Self::new(pack.iter().map(|(key, bytes)| (key.to_string(), bytes.to_vec())))
    }
}
