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
mod surface;
use adapter::FEATURES;
use adapter::adapter_info;
use adapter::capabilities;
pub use buffer::Buffer;
pub use command::CommandBuffer;
pub use command::CommandEncoder;
use ffi::*;
use inline::*;
pub use pipeline::BindGroup;
pub use pipeline::BindGroupLayout;
pub use pipeline::ComputePipeline;
pub use pipeline::PipelineLayout;
pub use pipeline::RenderPipeline;
pub use pipeline::Sampler;
pub use pipeline::ShaderModule;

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

pub(crate) mod stats {
    use core::sync::atomic::AtomicU64;
    use core::sync::atomic::Ordering::Relaxed;
    pub static BLOCKS: AtomicU64 = AtomicU64::new(0);
    pub static RING_WAITS: AtomicU64 = AtomicU64::new(0);
    pub static SUBMITS: AtomicU64 = AtomicU64::new(0);
    pub static SUBMIT_TICKS: AtomicU64 = AtomicU64::new(0);
    pub static ACQUIRE_TICKS: AtomicU64 = AtomicU64::new(0);
    pub static FRAME_WAIT_TICKS: AtomicU64 = AtomicU64::new(0);
    static PIPELINES: AtomicU64 = AtomicU64::new(0);
    static PIPELINE_TICKS: AtomicU64 = AtomicU64::new(0);
    static PRESENTS: AtomicU64 = AtomicU64::new(0);
    static STARTED: AtomicU64 = AtomicU64::new(0);
    pub const FRAMES: u64 = 300;

    #[cfg(target_arch = "aarch64")]
    pub fn ticks() -> u64 {
        let t: u64;
        unsafe { core::arch::asm!("mrs {}, cntpct_el0", out(reg) t) };
        t
    }

    #[cfg(not(target_arch = "aarch64"))]
    pub fn ticks() -> u64 {
        0
    }

    pub fn ms(ticks: u64) -> f64 {
        ticks as f64 / 19_200.0
    }

    pub fn pipeline(started: u64) {
        PIPELINES.fetch_add(1, Relaxed);
        PIPELINE_TICKS.fetch_add(ticks() - started, Relaxed);
    }

    pub fn present() {
        let now = ticks();
        let n = PRESENTS.fetch_add(1, Relaxed) + 1;
        if n == 1 {
            STARTED.store(now, Relaxed);
            log::info!(
                "deko3d: first present: {} pipelines made in {:.0} ms, {} blocks made",
                PIPELINES.swap(0, Relaxed),
                ms(PIPELINE_TICKS.swap(0, Relaxed)),
                BLOCKS.swap(0, Relaxed),
            );
            return;
        }
        if n % FRAMES != 1 {
            return;
        }
        let span = now - STARTED.swap(now, Relaxed);
        let frames = FRAMES as f64;
        log::info!(
            "deko3d: {:.1} fps ({:.1} ms a frame): {:.1} ms acquiring, {:.1} ms waiting for the frame before, {:.1} ms submitting ({:.1} submits) a frame; {} blocks made, {} ring waits, {} pipelines made in {:.0} ms",
            frames * 1000.0 / ms(span),
            ms(span) / frames,
            ms(ACQUIRE_TICKS.swap(0, Relaxed)) / frames,
            ms(FRAME_WAIT_TICKS.swap(0, Relaxed)) / frames,
            ms(SUBMIT_TICKS.swap(0, Relaxed)) / frames,
            SUBMITS.swap(0, Relaxed) as f64 / frames,
            BLOCKS.swap(0, Relaxed),
            RING_WAITS.swap(0, Relaxed),
            PIPELINES.swap(0, Relaxed),
            ms(PIPELINE_TICKS.swap(0, Relaxed)),
        );
    }
}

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
pub struct Adapter;

#[derive(Debug)]
struct CodeMemory {
    mem_block: DkMemBlock,
    used: u32,
}

impl CodeMemory {
    fn load(&mut self, dksh: &[u8]) -> Option<Box<DkShader>> {
        let word = |i: usize| -> Option<u32> { Some(u32::from_le_bytes(dksh.get(i * 4..i * 4 + 4)?.try_into().ok()?)) };
        let [magic, _, control, code, _, programs] = [word(0)?, word(1)?, word(2)?, word(3)?, word(4)?, word(5)?];
        if magic != 0x4853_4b44 || programs != 1 || control as usize + code as usize > dksh.len() {
            log::error!("deko3d: not a one-program DKSH ({} bytes)", dksh.len());
            return None;
        }
        let offset = align_up(self.used as u64, DK_SHADER_CODE_ALIGNMENT as u64) as u32;
        if offset as u64 + code as u64 > (CODE_MEMORY_SIZE - DK_SHADER_CODE_UNUSABLE_SIZE) as u64 {
            log::error!("deko3d: shader code memory full");
            return None;
        }
        unsafe {
            let dst = dkMemBlockGetCpuAddr(self.mem_block).cast::<u8>().add(offset as usize);
            ptr::copy_nonoverlapping(dksh.as_ptr().add(control as usize), dst, code as usize);
        }
        self.used = offset + code;
        let mut maker = unsafe { core::mem::zeroed::<DkShaderMaker>() };
        unsafe { dkShaderMakerDefaults(&mut maker, self.mem_block, offset) };
        maker.control = dksh.as_ptr().cast();
        maker.programId = 0;
        let mut shader = Box::new(unsafe { core::mem::zeroed::<DkShader>() });
        unsafe { dkShaderInitialize(&mut *shader, &maker) };
        Some(shader)
    }
}

#[derive(Debug)]
struct Descriptors {
    images: DkMemBlock,
    samplers: DkMemBlock,
    free_images: Vec<u32>,
    free_samplers: Vec<u32>,
}

impl Descriptors {
    fn new_image(&mut self, view: &DkImageView, load_store: bool) -> Option<u32> {
        let i = self.free_images.pop()?;
        unsafe {
            let d = dkMemBlockGetCpuAddr(self.images)
                .cast::<DkImageDescriptor>()
                .add(i as usize);
            dkImageDescriptorInitialize(d, view, load_store, false);
        }
        Some(i)
    }
    fn new_sampler(&mut self, m: &DkSampler) -> Option<u32> {
        let i = self.free_samplers.pop()?;
        unsafe {
            let d = dkMemBlockGetCpuAddr(self.samplers)
                .cast::<DkSamplerDescriptor>()
                .add(i as usize);
            dkSamplerDescriptorInitialize(d, m);
        }
        Some(i)
    }
}

#[derive(Debug)]
pub(crate) struct Shared {
    pub(crate) device: DkDevice,
    queue: DkQueue,

    queue_lock: Mutex<QueueState>,
    zeros: DkMemBlock,
    code: Mutex<CodeMemory>,
    descriptors: Mutex<Descriptors>,
    ubo: DkMemBlock,

    buffers: Mutex<buffer::Pool>,
}

unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

impl Shared {
    fn lock_queue(&self) -> parking_lot::MutexGuard<'_, QueueState> {
        static TOLD: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
        self.queue_lock.try_lock().unwrap_or_else(|| {
            if !TOLD.swap(true, core::sync::atomic::Ordering::Relaxed) {
                log::warn!("deko3d: two threads used the queue at once");
            }
            self.queue_lock.lock()
        })
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        unsafe {
            dkQueueWaitIdle(self.queue);
            dkQueueDestroy(self.queue);
            self.buffers.get_mut().destroy();
            dkMemBlockDestroy(self.zeros);
            dkMemBlockDestroy(self.code.get_mut().mem_block);
            let d = self.descriptors.get_mut();
            dkMemBlockDestroy(d.images);
            dkMemBlockDestroy(d.samplers);
            dkMemBlockDestroy(self.ubo);
            dkDeviceDestroy(self.device);
        }
        log::warn!("deko3d: device destroyed");
    }
}

#[derive(Debug)]
pub struct Device {
    shared: Arc<Shared>,
}
#[derive(Debug)]
pub struct Queue {
    shared: Arc<Shared>,
}

#[derive(Debug)]
struct Swapchain {
    dk: DkSwapchain,
    memory: DkMemBlock,
    _shared: Arc<Shared>,
    images: Vec<DkImage>,
    queue: DkQueue,
    format: wgt::TextureFormat,
    last_frame: Option<Box<DkFence>>,
}

#[derive(Debug)]
pub struct Surface {
    window: *mut c_void,
    swapchain: Mutex<Option<Swapchain>>,
}

unsafe impl Send for Surface {}
unsafe impl Sync for Surface {}

#[derive(Debug)]
pub struct Texture {
    image: Box<DkImage>,

    mem_block: Option<DkMemBlock>,
    _shared: Option<Arc<Shared>>,
    format: wgt::TextureFormat,
    samples: u32,

    is_3d: bool,

    layers: u32,

    slot: Option<i32>,
}

impl Texture {
    fn is_3d(&self) -> bool {
        self.is_3d
    }
}

unsafe impl Send for Texture {}
unsafe impl Sync for Texture {}

#[derive(Debug)]
pub struct TextureView {
    view: DkImageView,

    descriptor: Option<u32>,
    format: wgt::TextureFormat,
}

unsafe impl Send for TextureView {}
unsafe impl Sync for TextureView {}

#[derive(Debug)]
pub struct Resource;

#[derive(Debug, Default)]
struct QueueState {
    in_flight: u32,

    unfenced: u32,
    fenced: std::collections::VecDeque<(Box<DkFence>, u32)>,
}

unsafe impl Send for QueueState {}

impl QueueState {
    fn add(&mut self, entries: u32) {
        self.in_flight += entries;
        self.unfenced += entries;
    }

    fn fenced(&mut self, fence: Box<DkFence>) {
        self.fenced.push_back((fence, core::mem::take(&mut self.unfenced)));
    }

    fn reclaim(&mut self) {
        while let Some((fence, entries)) = self.fenced.front_mut() {
            if unsafe { dkFenceWait(&mut **fence, 0) } != DkResult::DkResult_Success {
                break;
            }
            self.in_flight = self.in_flight.saturating_sub(*entries);
            self.fenced.pop_front();
        }
    }

    fn idle(&mut self) {
        self.in_flight = 0;
        self.unfenced = 0;
        self.fenced.clear();
    }
}

const RING_BUDGET: u32 = 1536;
const FLUSH_ENTRIES: u32 = 4;

#[derive(Debug, Default)]
struct Pending {
    completed: hal::FenceValue,
    in_flight: Vec<(hal::FenceValue, Box<DkFence>)>,
}

#[derive(Debug)]
pub struct Fence {
    state: Mutex<Pending>,
}

unsafe impl Send for Fence {}
unsafe impl Sync for Fence {}

impl Fence {
    fn poll(&self) -> hal::FenceValue {
        let mut state = self.state.lock();
        while let Some((value, fence)) = state.in_flight.first_mut() {
            if unsafe { dkFenceWait(&mut **fence, 0) } != DkResult::DkResult_Success {
                break;
            }
            let value = *value;
            state.completed = state.completed.max(value);
            state.in_flight.remove(0);
        }
        state.completed
    }
}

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
