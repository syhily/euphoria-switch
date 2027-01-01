#![allow(
    clippy::missing_safety_doc,
    non_snake_case,
    unreachable_pub,
    unused_imports,
    unused_variables,
    unused_mut,
    dead_code
)]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::OnceLock;

use euphoria_switch::deko3d::ffi::DkAllocFunc;
use euphoria_switch::deko3d::ffi::DkBarrier;
use euphoria_switch::deko3d::ffi::DkBlendState;
use euphoria_switch::deko3d::ffi::DkBufExtents;
use euphoria_switch::deko3d::ffi::DkCmdBuf;
use euphoria_switch::deko3d::ffi::DkCmdBufAddMemFunc;
use euphoria_switch::deko3d::ffi::DkCmdBufMaker;
use euphoria_switch::deko3d::ffi::DkCmdList;
use euphoria_switch::deko3d::ffi::DkColorState;
use euphoria_switch::deko3d::ffi::DkColorWriteState;
use euphoria_switch::deko3d::ffi::DkCopyBuf;
use euphoria_switch::deko3d::ffi::DkDepthStencilState;
use euphoria_switch::deko3d::ffi::DkDevice;
use euphoria_switch::deko3d::ffi::DkDeviceMaker;
use euphoria_switch::deko3d::ffi::DkFace;
use euphoria_switch::deko3d::ffi::DkFence;
use euphoria_switch::deko3d::ffi::DkFreeFunc;
use euphoria_switch::deko3d::ffi::DkGpuAddr;
use euphoria_switch::deko3d::ffi::DkIdxFormat;
use euphoria_switch::deko3d::ffi::DkImage;
use euphoria_switch::deko3d::ffi::DkImageDescriptor;
use euphoria_switch::deko3d::ffi::DkImageLayout;
use euphoria_switch::deko3d::ffi::DkImageLayoutMaker;
use euphoria_switch::deko3d::ffi::DkImageRect;
use euphoria_switch::deko3d::ffi::DkImageView;
use euphoria_switch::deko3d::ffi::DkMemBlock;
use euphoria_switch::deko3d::ffi::DkMemBlockMaker;
use euphoria_switch::deko3d::ffi::DkMultisampleState;
use euphoria_switch::deko3d::ffi::DkPrimitive;
use euphoria_switch::deko3d::ffi::DkQueue;
use euphoria_switch::deko3d::ffi::DkQueueMaker;
use euphoria_switch::deko3d::ffi::DkRasterizerState;
use euphoria_switch::deko3d::ffi::DkResHandle;
use euphoria_switch::deko3d::ffi::DkResult;
use euphoria_switch::deko3d::ffi::DkSampler;
use euphoria_switch::deko3d::ffi::DkSamplerDescriptor;
use euphoria_switch::deko3d::ffi::DkScissor;
use euphoria_switch::deko3d::ffi::DkShader;
use euphoria_switch::deko3d::ffi::DkShaderMaker;
use euphoria_switch::deko3d::ffi::DkStage;
use euphoria_switch::deko3d::ffi::DkStageFlag_Compute;
use euphoria_switch::deko3d::ffi::DkSwapchain;
use euphoria_switch::deko3d::ffi::DkSwapchainMaker;
use euphoria_switch::deko3d::ffi::DkViewport;
use euphoria_switch::deko3d::ffi::DkVtxAttribState;
use euphoria_switch::deko3d::ffi::DkVtxBufferState;
use parking_lot::Mutex;
use wgpu_hal as hal;
use wgpu_types as wgt;

struct MemObj {
    key: usize,
    cpu_ret: usize,
    size: u32,
    flags: u32,
    gpu: u64,
    backing: Vec<u8>,
}

struct CmdBufObj {
    open_blocks: Vec<usize>,
}

#[derive(Default)]
pub(super) struct MockState {
    live_devices: i32,
    live_queues: i32,
    live_cmdbufs: i32,
    live_blocks: BTreeMap<usize, u32>,
    pub(super) peak_blocks: usize,
    pub(super) peak_bytes: u64,
    image_ranges: Vec<(usize, u32)>,
    live_bytes: u64,
    destroyed_blocks: Vec<(usize, u32, u32)>,
    double_destroy: bool,
    next_key: usize,
    next_gpu: u64,

    device_alloc: DkAllocFunc,
    device_free: DkFreeFunc,
    device_user: usize,
    cmd_callbacks: BTreeMap<usize, (usize, DkCmdBufAddMemFunc)>,
    total_cmd_create: usize,
    pub(super) barrier_log: Vec<(DkBarrier, u32)>,
    last_finished_cmd: usize,

    fail_device_create: bool,
    fail_queue_create: bool,
    fail_cmd_buf_create: bool,
    fail_alloc_at: Option<usize>,
    null_cpu_alloc_index: Option<usize>,
    mem_block_calls: Vec<u32>,

    queue_scratch: u32,
    queue_error_state: bool,
    pub(super) fence_done_times: u32,
    submitted_lists: Vec<usize>,
    finished_lists: Vec<usize>,
    list_mem_blocks: BTreeMap<usize, Vec<usize>>,

    pub(super) shader_init_calls: usize,
    force_invalid_shader: bool,
    img_desc_init: usize,

    barrier_calls: usize,
    render_target_binds: Vec<u32>,
    clear_color_calls: usize,
    pub(super) dispatches: Vec<(u32, u32, u32)>,
    pub(super) compute_uniforms: Vec<(u32, u64, u32)>,
    pub(super) compute_storage: Vec<(u32, u64, u32)>,
    pub(super) image_handles: Vec<u32>,
    pub(super) sampled_handles: Vec<u32>,
    pub(super) texture_binds: Vec<(DkStage, u32, u32)>,
    pub(super) readbacks: usize,
    pub(super) dispatch_barriers: Vec<usize>,
    pub(super) cache_flushes: Vec<(usize, u32, u32, bool)>,
    pub(super) full_barriers: Vec<usize>,
    bind_shader_calls: Vec<u32>,
    copy_buffer_sizes: Vec<u32>,
    pub(super) present_calls: Vec<i32>,
    block_events: Vec<(u32, u32)>,
}

impl MockState {
    pub(super) fn live_totals(&self) -> (usize, u64) {
        (self.live_blocks.len(), self.live_bytes)
    }
}

pub(super) fn state() -> &'static Mutex<MockState> {
    static S: OnceLock<Mutex<MockState>> = OnceLock::new();
    S.get_or_init(|| {
        Mutex::new(MockState {
            next_key: 1,
            next_gpu: 0x1_0000_0000,
            ..MockState::default()
        })
    })
}

fn reset_mock() {
    *state().lock() = MockState {
        next_key: 1,
        next_gpu: 0x1_0000_0000,
        ..MockState::default()
    };
}
#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufAddMemory(obj: DkCmdBuf, mem: DkMemBlock, _offset: u32, _size: u32) {
    // SAFETY: obj is a live mock command buffer exclusively used by its owning Recording.
    // SAFETY: mem is a live mock MemObj handle passed to the callback by Recording.
    let key = unsafe { (*(mem as *const MemObj)).key };
    // SAFETY: obj is a live mock command buffer exclusively used by its owning Recording.
    unsafe { (*(obj as *mut CmdBufObj)).open_blocks.push(key) };
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufBarrier(obj: DkCmdBuf, mode: DkBarrier, invalidateFlags: u32) {
    let mut g = state().lock();
    g.barrier_calls += 1;
    let at = g.barrier_log.len();
    if mode == DkBarrier::DkBarrier_Full {
        g.full_barriers.push(at);
    }
    g.barrier_log.push((mode, invalidateFlags));
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufBindBlendStates(
    obj: DkCmdBuf,
    firstId: u32,
    states: *const DkBlendState,
    numStates: u32,
) {
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufBindColorState(obj: DkCmdBuf, state: *const DkColorState) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufBindColorWriteState(obj: DkCmdBuf, state: *const DkColorWriteState) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufBindDepthStencilState(obj: DkCmdBuf, state: *const DkDepthStencilState) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufBindIdxBuffer(obj: DkCmdBuf, format: DkIdxFormat, address: DkGpuAddr) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufBindImageDescriptorSet(obj: DkCmdBuf, setAddr: DkGpuAddr, numDescriptors: u32) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufBindImages(
    obj: DkCmdBuf,
    stage: DkStage,
    firstId: u32,
    handles: *const DkResHandle,
    numHandles: u32,
) {
    if stage == DkStage::DkStage_Compute && numHandles == 1 {
        // SAFETY: deko3d requires one live handle for a single binding.
        state().lock().image_handles.push(unsafe { *handles } & 0xfffff);
    }
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufBindMultisampleState(obj: DkCmdBuf, state: *const DkMultisampleState) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufBindRasterizerState(obj: DkCmdBuf, state: *const DkRasterizerState) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufBindRenderTargets(
    obj: DkCmdBuf,
    colorTargets: *const *const DkImageView,
    numColorTargets: u32,
    depthTarget: *const DkImageView,
) {
    state().lock().render_target_binds.push(numColorTargets);
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufBindSamplerDescriptorSet(obj: DkCmdBuf, setAddr: DkGpuAddr, numDescriptors: u32) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufBindShaders(
    obj: DkCmdBuf,
    stageMask: u32,
    shaders: *const *const DkShader,
    numShaders: u32,
) {
    state().lock().bind_shader_calls.push(stageMask);
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufBindStorageBuffers(
    obj: DkCmdBuf,
    stage: DkStage,
    firstId: u32,
    buffers: *const DkBufExtents,
    numBuffers: u32,
) {
    if stage == DkStage::DkStage_Compute && numBuffers == 1 {
        // SAFETY: deko3d requires one live extent for a single binding.
        let extent = unsafe { *buffers };
        state().lock().compute_storage.push((firstId, extent.addr, extent.size));
    }
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufBindTextures(
    obj: DkCmdBuf,
    stage: DkStage,
    firstId: u32,
    handles: *const DkResHandle,
    numHandles: u32,
) {
    let mut g = state().lock();
    g.texture_binds.push((stage, firstId, numHandles));
    if stage == DkStage::DkStage_Compute && numHandles == 1 {
        // SAFETY: deko3d requires one live handle for a single binding.
        g.sampled_handles.push(unsafe { *handles } & 0xfffff);
    }
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufBindUniformBuffers(
    obj: DkCmdBuf,
    stage: DkStage,
    firstId: u32,
    buffers: *const DkBufExtents,
    numBuffers: u32,
) {
    if stage == DkStage::DkStage_Compute && numBuffers == 1 {
        // SAFETY: deko3d requires one live extent for a single binding.
        let extent = unsafe { *buffers };
        state()
            .lock()
            .compute_uniforms
            .push((firstId, extent.addr, extent.size));
    }
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufBindVtxAttribState(obj: DkCmdBuf, attribs: *const DkVtxAttribState, numAttribs: u32) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufBindVtxBufferState(obj: DkCmdBuf, buffers: *const DkVtxBufferState, numBuffers: u32) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufBindVtxBuffers(
    obj: DkCmdBuf,
    firstId: u32,
    buffers: *const DkBufExtents,
    numBuffers: u32,
) {
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufClear(obj: DkCmdBuf) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufClearColor(obj: DkCmdBuf, targetId: u32, clearMask: u32, clearData: *const c_void) {
    state().lock().clear_color_calls += 1;
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufClearDepthStencil(
    obj: DkCmdBuf,
    clearDepth: bool,
    depthValue: f32,
    stencilMask: u8,
    stencilValue: u8,
) {
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufCopyBuffer(obj: DkCmdBuf, srcAddr: DkGpuAddr, dstAddr: DkGpuAddr, size: u32) {
    state().lock().copy_buffer_sizes.push(size);
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufCopyBufferToImage(
    obj: DkCmdBuf,
    src: *const DkCopyBuf,
    dstView: *const DkImageView,
    dstRect: *const DkImageRect,
    flags: u32,
) {
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufCopyImage(
    obj: DkCmdBuf,
    srcView: *const DkImageView,
    srcRect: *const DkImageRect,
    dstView: *const DkImageView,
    dstRect: *const DkImageRect,
    flags: u32,
) {
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufCopyImageToBuffer(
    obj: DkCmdBuf,
    srcView: *const DkImageView,
    srcRect: *const DkImageRect,
    dst: *const DkCopyBuf,
    flags: u32,
) {
    state().lock().readbacks += 1;
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufCreate(maker: *const DkCmdBufMaker) -> DkCmdBuf {
    let (user, cb_add, ptr) = {
        let s = state();
        let mut g = s.lock();
        if g.fail_cmd_buf_create {
            return core::ptr::null_mut();
        }
        let ptr = Box::into_raw(Box::new(CmdBufObj {
            open_blocks: Vec::new(),
        }));
        g.live_cmdbufs += 1;
        g.total_cmd_create += 1;
        // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
        let (user, cb_add) = unsafe { ((*maker).userData, (*maker).cbAddMem) };
        g.cmd_callbacks.insert(ptr as usize, (user as usize, cb_add));
        (user, cb_add, ptr)
    };
    if let Some(cb_add) = cb_add {
        // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
        unsafe { cb_add(user, ptr as DkCmdBuf, 65536) };
    }
    ptr as DkCmdBuf
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufDestroy(obj: DkCmdBuf) {
    if !obj.is_null() {
        let mut g = state().lock();
        g.live_cmdbufs -= 1;
        g.cmd_callbacks.remove(&(obj as usize));
        drop(g);
        // SAFETY: Mock command buffers come from Box::into_raw and are destroyed once by Recording::drop.
        unsafe {
            drop(Box::from_raw(obj as *mut CmdBufObj));
        }
    }
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufDispatchCompute(obj: DkCmdBuf, numGroupsX: u32, numGroupsY: u32, numGroupsZ: u32) {
    let mut g = state().lock();
    let barriers = g.barrier_calls;
    g.dispatch_barriers.push(barriers);
    g.dispatches.push((numGroupsX, numGroupsY, numGroupsZ));
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufDispatchComputeIndirect(obj: DkCmdBuf, indirect: DkGpuAddr) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufDraw(
    obj: DkCmdBuf,
    prim: DkPrimitive,
    vertexCount: u32,
    instanceCount: u32,
    firstVertex: u32,
    firstInstance: u32,
) {
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufDrawIndexed(
    obj: DkCmdBuf,
    prim: DkPrimitive,
    indexCount: u32,
    instanceCount: u32,
    firstIndex: u32,
    vertexOffset: i32,
    firstInstance: u32,
) {
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufDrawIndexedIndirect(obj: DkCmdBuf, prim: DkPrimitive, indirect: DkGpuAddr) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufDrawIndirect(obj: DkCmdBuf, prim: DkPrimitive, indirect: DkGpuAddr) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufFinishList(obj: DkCmdBuf) -> DkCmdList {
    let mut g = state().lock();
    g.next_key += 1;
    let key = g.next_key;
    g.last_finished_cmd = obj as usize;
    g.finished_lists.push(key);
    // SAFETY: obj is a live mock command buffer exclusively used by its owning Recording.
    // SAFETY: obj is a live mock command buffer exclusively used by its owning Recording.
    let blocks = unsafe { std::mem::take(&mut (*(obj as *mut CmdBufObj)).open_blocks) };
    g.list_mem_blocks.insert(key, blocks);
    key
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufPushConstants(
    obj: DkCmdBuf,
    uboAddr: DkGpuAddr,
    uboSize: u32,
    offset: u32,
    size: u32,
    data: *const c_void,
) {
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufResolveImage(obj: DkCmdBuf, srcView: *const DkImageView, dstView: *const DkImageView) {
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufSetBlendConst(obj: DkCmdBuf, red: f32, green: f32, blue: f32, alpha: f32) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufSetDepthBias(obj: DkCmdBuf, constantFactor: f32, clamp: f32, slopeFactor: f32) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufSetPrimitiveRestart(obj: DkCmdBuf, enable: bool, index: u32) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufSetSampleMask(obj: DkCmdBuf, mask: u32) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufSetScissors(
    obj: DkCmdBuf,
    firstId: u32,
    scissors: *const DkScissor,
    numScissors: u32,
) {
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufSetStencil(obj: DkCmdBuf, face: DkFace, mask: u8, funcRef: u8, funcMask: u8) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkCmdBufSetViewports(
    obj: DkCmdBuf,
    firstId: u32,
    viewports: *const DkViewport,
    numViewports: u32,
) {
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkDeviceCreate(maker: *const DkDeviceMaker) -> DkDevice {
    let s = state();
    let mut g = s.lock();
    if g.fail_device_create {
        return core::ptr::null_mut();
    }
    g.live_devices += 1;
    // SAFETY: maker is non-null for the duration of dkDeviceCreate; callbacks are copied out.
    let (alloc, free, user) = unsafe { ((*maker).cbAlloc, (*maker).cbFree, (*maker).userData) };
    g.device_alloc = alloc;
    g.device_free = free;
    g.device_user = user as usize;
    drop(g);
    Box::into_raw(Box::new(())) as DkDevice
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkDeviceDestroy(obj: DkDevice) {
    let s = state();
    let mut g = s.lock();
    if !obj.is_null() {
        g.live_devices -= 1;
        drop(g);
        // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
        unsafe {
            drop(Box::from_raw(obj as *mut ()));
        }
    }
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkFenceWait(obj: *mut DkFence, timeout_ns: i64) -> DkResult {
    let mut g = state().lock();
    if g.fence_done_times > 0 {
        g.fence_done_times -= 1;
        return DkResult::DkResult_Success;
    }
    DkResult::DkResult_Timeout
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkImageDescriptorInitialize(
    obj: *mut DkImageDescriptor,
    view: *const DkImageView,
    usesLoadOrStore: bool,
    decayMS: bool,
) {
    state().lock().img_desc_init += 1;
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkImageInitialize(
    obj: *mut DkImage,
    layout: *const DkImageLayout,
    memBlock: DkMemBlock,
    offset: u32,
) {
    if !obj.is_null() {
        // SAFETY: The mock device retains the supplied memory block throughout initialization.
        let key = unsafe { (*memBlock.cast::<MemObj>()).key };
        state().lock().image_ranges.push((key, offset));
        // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
        unsafe {
            std::ptr::write_bytes(obj as *mut u8, 0, 128);
            std::ptr::write_unaligned((obj as *mut u8).add(40) as *mut u64, 0x1000_0000);
            std::ptr::write_unaligned((obj as *mut u8).add(48) as *mut u64, 65536);
        }
    }
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkImageLayoutGetAlignment(obj: *const DkImageLayout) -> u32 {
    256
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkImageLayoutGetSize(obj: *const DkImageLayout) -> u64 {
    if obj.is_null() {
        return 4096;
    }
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    unsafe { std::ptr::read_unaligned((obj as *const u8).add(40) as *const u64) }
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkImageLayoutInitialize(obj: *mut DkImageLayout, maker: *const DkImageLayoutMaker) {
    if obj.is_null() || maker.is_null() {
        return;
    }
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    let m = unsafe { &*maker };
    let row = (u64::from(m.dimensions[0]) * 4 + 255) & !255;
    let size = (row * u64::from(m.dimensions[1].max(1)) * u64::from(m.dimensions[2].max(1))).max(4096);
    let l = obj as *mut u8;
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    unsafe {
        std::ptr::write_bytes(l, 0, 128);
        std::ptr::write_unaligned(l.add(40) as *mut u64, size);
        std::ptr::write_unaligned(l.add(56) as *mut u32, 256);
    }
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkMemBlockCreate(maker: *const DkMemBlockMaker) -> DkMemBlock {
    let s = state();
    let mut g = s.lock();
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    let size = unsafe { (*maker).size };
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    let flags = unsafe { (*maker).flags };
    let idx = g.mem_block_calls.len();
    g.mem_block_calls.push(size);
    if g.fail_alloc_at == Some(idx) {
        return core::ptr::null_mut();
    }
    let mut backing = vec![0u8; (size as usize).max(4096)];
    let real_cpu = backing.as_mut_ptr() as usize;
    let cpu_ret = if g.null_cpu_alloc_index == Some(idx) {
        0xdead_0000 + idx
    } else {
        real_cpu
    };
    let key = g.next_key;
    g.next_key += 1;
    let gpu = g.next_gpu;
    g.next_gpu += u64::from(size).next_multiple_of(65536);
    g.live_blocks.insert(key, size);
    g.live_bytes += u64::from(size);
    g.peak_blocks = g.peak_blocks.max(g.live_blocks.len());
    g.peak_bytes = g.peak_bytes.max(g.live_bytes);
    g.block_events.push((size, flags));
    let obj = Box::new(MemObj {
        key,
        cpu_ret,
        size,
        flags,
        gpu,
        backing,
    });
    drop(g);
    Box::into_raw(obj) as DkMemBlock
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkMemBlockDestroy(obj: DkMemBlock) {
    if obj.is_null() {
        return;
    }
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    let m = unsafe { &*(obj as *const MemObj) };
    let key = m.key;
    let sz = m.size;
    let fl = m.flags;
    let s = state();
    let mut g = s.lock();
    if g.live_blocks.remove(&key).is_some() {
        g.live_bytes -= u64::from(sz);
        drop(g);
        // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
        unsafe {
            drop(Box::from_raw(obj as *mut MemObj));
        }
        state().lock().destroyed_blocks.push((key, sz, fl));
    } else {
        g.double_destroy = true;
    }
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkMemBlockFlushCpuCache(obj: DkMemBlock, offset: u32, size: u32) -> DkResult {
    let mut g = state().lock();
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    let key = unsafe { (*(obj as *const MemObj)).key };
    let cached = g.live_blocks.contains_key(&key);
    g.cache_flushes.push((key, offset, size, cached));
    DkResult::DkResult_Success
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkMemBlockGetCpuAddr(obj: DkMemBlock) -> *mut c_void {
    if obj.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    let m = unsafe { &*(obj as *const MemObj) };
    if m.cpu_ret >= 0xdead_0000 && m.cpu_ret < 0xdead_1000 {
        return core::ptr::null_mut();
    }
    m.cpu_ret as *mut c_void
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkMemBlockGetGpuAddr(obj: DkMemBlock) -> DkGpuAddr {
    if obj.is_null() {
        return 0;
    }
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    unsafe { (*(obj as *const MemObj)).gpu }
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkQueueAcquireImage(obj: DkQueue, swapchain: DkSwapchain) -> ::core::ffi::c_int {
    0
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkQueueCreate(maker: *const DkQueueMaker) -> DkQueue {
    let s = state();
    let mut g = s.lock();
    if g.fail_queue_create {
        return core::ptr::null_mut();
    }
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    g.queue_scratch = unsafe { (*maker).perWarpScratchMemorySize };
    g.live_queues += 1;
    drop(g);
    Box::into_raw(Box::new(())) as DkQueue
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkQueueDestroy(obj: DkQueue) {
    // Every queue command reference must be dropped by reset/finish release model in tests.

    let s = state();
    let mut g = s.lock();
    if !obj.is_null() {
        g.live_queues -= 1;
        drop(g);
        // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
        unsafe {
            drop(Box::from_raw(obj as *mut ()));
        }
    }
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkQueueFlush(obj: DkQueue) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkQueueIsInErrorState(obj: DkQueue) -> bool {
    state().lock().queue_error_state
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkQueuePresentImage(obj: DkQueue, swapchain: DkSwapchain, imageSlot: ::core::ffi::c_int) {
    state().lock().present_calls.push(imageSlot);
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkQueueSignalFence(obj: DkQueue, fence: *mut DkFence, flush: bool) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkQueueSubmitCommands(obj: DkQueue, cmds: DkCmdList) {
    state().lock().submitted_lists.push(cmds);
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkQueueWaitIdle(obj: DkQueue) {
    state().lock().fence_done_times = u32::MAX;
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkSamplerDescriptorInitialize(obj: *mut DkSamplerDescriptor, sampler: *const DkSampler) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkShaderInitialize(obj: *mut DkShader, maker: *const DkShaderMaker) {
    let mut g = state().lock();
    g.shader_init_calls += 1;
    if !obj.is_null() {
        let sh = obj as *mut u8;
        // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
        unsafe {
            std::ptr::write_bytes(sh, 0, 128);
            std::ptr::write_unaligned(sh as *mut u32, 0x4853_4b44);
            std::ptr::write_unaligned(sh.add(4) as *mut u32, 5);
        }
    }
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkShaderIsValid(obj: *const DkShader) -> bool {
    if obj.is_null() {
        return false;
    }
    !state().lock().force_invalid_shader
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkSwapchainCreate(maker: *const DkSwapchainMaker) -> DkSwapchain {
    core::ptr::dangling_mut()
}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkSwapchainDestroy(obj: DkSwapchain) {}

#[unsafe(no_mangle)]
#[allow(non_snake_case, unused_variables)]
pub unsafe extern "C" fn dkSwapchainSetSwapInterval(obj: DkSwapchain, interval: u32) {}

type Api = euphoria_switch::deko3d::Api;

static TEST_LOCK: parking_lot::ReentrantMutex<parking_lot::RawMutex> =
    parking_lot::ReentrantMutex::new(<parking_lot::RawMutex as parking_lot::lock_api::RawMutex>::INIT);

pub(super) fn serial_lock() -> parking_lot::ReentrantMutexGuard<'static, parking_lot::RawMutex> {
    let g = TEST_LOCK.lock();
    assert_eq!(state().lock().live_devices, 0, "previous test leaked devices");
    assert_eq!(state().lock().live_blocks.len(), 0, "previous test leaked memblocks");
    reset_mock();
    g
}

pub(super) fn assert_no_leaks() {
    let g = state().lock();
    assert_eq!(g.live_blocks.len(), 0, "leaked memblocks");
    assert_eq!(g.live_queues, 0, "leaked queues");
    assert_eq!(g.live_devices, 0, "leaked devices");
    assert_eq!(g.live_cmdbufs, 0, "leaked command buffers");
    assert!(!g.double_destroy, "double-destroyed a memblock");
}

pub(super) fn instance() -> euphoria_switch::deko3d::Instance {
    use yu_shader::backend::glsl::Sampling;
    use yu_shader::plan;

    static STAGES: OnceLock<Vec<(String, Vec<u8>)>> = OnceLock::new();
    let stages = STAGES.get_or_init(|| {
        let dir = std::env::var_os("YU_DKSH_DIR").map(std::path::PathBuf::from);
        let mut by_key: std::collections::BTreeMap<String, naga::ShaderStage> = Default::default();
        for variant in plan::stages() {
            let stage = plan::deko3d_glsl(variant, &mut Sampling::default()).unwrap();
            by_key.entry(stage.key).or_insert(variant.stage);
        }
        by_key
            .into_iter()
            .map(|(key, stage)| {
                let data = if let Some(dir) = &dir {
                    std::fs::read(dir.join(format!("{key}.dksh"))).unwrap()
                } else {
                    let mut data = vec![0u8; 512];
                    let kind = match stage {
                        naga::ShaderStage::Vertex => 0,
                        naga::ShaderStage::Fragment => 1,
                        naga::ShaderStage::Compute => 5,
                        _ => unreachable!(),
                    };
                    let words = [0x48534b44u32, 24, 256, 256, 24, 1, kind, 0, 32, 0, 0, 2048];
                    for (word, dst) in words.iter().zip(data.chunks_exact_mut(4)) {
                        dst.copy_from_slice(&word.to_le_bytes());
                    }
                    data
                };
                (key, data)
            })
            .collect()
    });
    euphoria_switch::deko3d::Instance::with_shaders(stages.clone())
}

pub(super) unsafe fn public_open() -> Result<hal::OpenDevice<Api>, hal::DeviceError> {
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    unsafe {
        let inst = instance();
        let adapters = hal::Instance::enumerate_adapters(&inst, None);
        assert_eq!(adapters.len(), 1);
        let ad = adapters.into_iter().next().unwrap().adapter;
        hal::Adapter::open(
            &ad,
            wgt::Features::empty(),
            &wgt::Limits::default(),
            &wgt::MemoryHints::default(),
        )
    }
}

type CsBundle = (
    <Api as hal::Api>::ComputePipeline,
    <Api as hal::Api>::PipelineLayout,
    <Api as hal::Api>::BindGroupLayout,
    <Api as hal::Api>::ShaderModule,
);

fn create_cs_module_and_pipeline(
    dev: &<Api as hal::Api>::Device,
    wgsl: &str,
    entry: &str,
    label: &str,
    entries: &[wgt::BindGroupLayoutEntry],
) -> Result<CsBundle, hal::PipelineError> {
    let parsed = naga::front::wgsl::parse_str(wgsl).unwrap();
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&parsed)
        .unwrap();
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    unsafe {
        use hal::Device as _;

        let module = dev
            .create_shader_module(
                &hal::ShaderModuleDescriptor {
                    label: Some(label),
                    runtime_checks: wgt::ShaderRuntimeChecks::unchecked(),
                },
                hal::ShaderInput::Naga(hal::NagaShader {
                    module: std::borrow::Cow::Owned(parsed),
                    info,
                    debug_source: None,
                }),
            )
            .unwrap();
        let bgl = dev
            .create_bind_group_layout(&hal::BindGroupLayoutDescriptor {
                label: None,
                flags: hal::BindGroupLayoutFlags::empty(),
                entries,
            })
            .unwrap();
        let bl = [Some(&bgl)];
        let pl = dev
            .create_pipeline_layout(&hal::PipelineLayoutDescriptor {
                label: None,
                flags: hal::PipelineLayoutFlags::empty(),
                bind_group_layouts: &bl,
                immediate_size: 0,
            })
            .unwrap();
        let constants = naga::back::PipelineConstants::default();
        let desc: hal::ComputePipelineDescriptor<'_, _, _, euphoria_switch::deko3d::Resource> =
            hal::ComputePipelineDescriptor {
                label: Some(label),
                layout: &pl,
                stage: hal::ProgrammableStage {
                    module: &module,
                    entry_point: entry,
                    constants: &constants,
                    zero_initialize_workgroup_memory: true,
                },
                cache: None,
            };
        dev.create_compute_pipeline(&desc).map(|pipe| (pipe, pl, bgl, module))
    }
}

#[test]
fn adapter_open_public_trait_happy_path_sets_flags_and_scratch_budget() {
    let _guard = serial_lock();
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    let open = unsafe { public_open() }.expect("open should succeed");
    {
        let g = state().lock();
        assert_eq!(g.live_devices, 1);
        assert_eq!(g.live_queues, 1);
        assert_eq!(g.live_blocks.len(), 6);
        assert_eq!(g.queue_scratch, 4096);
        assert_eq!(g.queue_scratch % 512, 0);
        assert_eq!(g.img_desc_init, 1, "placeholder slot 0 descriptor initialized");

        let ph4k: Vec<u32> = g
            .block_events
            .iter()
            .filter(|(sz, _)| *sz == 4096)
            .map(|(_, fl)| *fl)
            .collect();
        assert_eq!(ph4k.len(), 2, "ubo and placeholder are 4096-byte blocks");
        assert!(
            ph4k.iter().any(|f| (f & 1) != 0 && (f & 32) != 0),
            "placeholder has CPU access and Image flag"
        );
    }
    drop(open.device);
    drop(open.queue);
    assert_no_leaks();
}

#[test]
fn adapter_open_public_trait_fault_injection_leaves_zero_resources() {
    for fail_index in 0..6usize {
        let _guard = serial_lock();
        state().lock().fail_alloc_at = Some(fail_index);
        // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
        let err = unsafe { public_open() }.unwrap_err();
        assert_eq!(err, hal::DeviceError::OutOfMemory);
        assert_no_leaks();
        assert_eq!(state().lock().destroyed_blocks.len(), fail_index);
    }

    let _guard = serial_lock();
    state().lock().fail_queue_create = true;
    assert!(matches!(
        // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
        unsafe { public_open() }.err(),
        Some(hal::DeviceError::OutOfMemory)
    ));
    assert_no_leaks();

    let _guard = serial_lock();
    state().lock().fail_device_create = true;
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    assert!(matches!(unsafe { public_open() }.err(), Some(hal::DeviceError::Lost)));
    assert_no_leaks();

    for (alloc_index, label) in [(5usize, "placeholder"), (2, "images"), (3, "samplers")] {
        let _guard = serial_lock();
        state().lock().null_cpu_alloc_index = Some(alloc_index);
        assert!(
            // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
            matches!(unsafe { public_open() }.err(), Some(hal::DeviceError::Unexpected)),
            "{label} CPU null"
        );
        assert_no_leaks();
        assert_eq!(state().lock().destroyed_blocks.len(), 6);
    }
}

#[test]
fn public_compute_pipeline_caches_shaders_and_dispatches_via_command_stream() {
    let _guard = serial_lock();
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    let open = unsafe { public_open() }.expect("open");
    let dev = open.device;
    let queue = open.queue;

    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    unsafe {
        use hal::CommandEncoder as _;
        use hal::Device as _;
        use hal::Queue as _;

        let wgsl = r#"
@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
}
"#;
        let wgsl_for_mod = yu_shader::shaders::EXACT_COMPOSE;
        let exact_entries = yu_shader::layouts::exact_composite_entries();
        let (pipe, pl, bgl, module) = create_cs_module_and_pipeline(
            &dev,
            wgsl_for_mod,
            "exact_compose_main",
            "exact compose",
            &exact_entries,
        )
        .expect("exact compose pipeline compiles from DKSH");
        let (pipe2, pl2, bgl2, module2) = create_cs_module_and_pipeline(
            &dev,
            wgsl_for_mod,
            "exact_compose_main",
            "exact compose 2",
            &exact_entries,
        )
        .expect("second pipeline");
        assert_eq!(
            state().lock().shader_init_calls,
            1,
            "second pipeline reuses cached shader without dkShaderInitialize"
        );

        let mut enc = dev
            .create_command_encoder(&hal::CommandEncoderDescriptor {
                label: None,
                queue: &queue,
            })
            .unwrap();
        enc.begin_encoding(Some("cp")).unwrap();
        enc.begin_compute_pass(&hal::ComputePassDescriptor {
            label: Some("cp"),
            timestamp_writes: None,
        });
        enc.set_compute_pipeline(&pipe);
        enc.dispatch_workgroups([2, 3, 4]);
        enc.end_compute_pass();
        let cmd = enc.end_encoding().unwrap();

        let fence = dev.create_fence().unwrap();
        queue.submit(&[&cmd], &[], (&fence, 1)).unwrap();
        assert_eq!(state().lock().dispatches, vec![(2, 3, 4)]);
        assert!(
            state()
                .lock()
                .bind_shader_calls
                .contains(&euphoria_switch::deko3d::ffi::DkStageFlag_Compute)
        );
        assert_eq!(
            state().lock().submitted_lists.len(),
            1,
            "single compute pass produces one submitted DkCmdList"
        );

        dev.destroy_fence(fence);
        drop(cmd);
        drop(enc);
        dev.destroy_compute_pipeline(pipe);
        dev.destroy_compute_pipeline(pipe2);
        dev.destroy_pipeline_layout(pl);
        dev.destroy_pipeline_layout(pl2);
        dev.destroy_bind_group_layout(bgl);
        dev.destroy_bind_group_layout(bgl2);
        dev.destroy_shader_module(module);
        dev.destroy_shader_module(module2);
    }
    drop(queue);
    drop(dev);
    assert_no_leaks();
}

#[test]
fn public_compute_pipeline_rejects_missing_dksh_with_linkage_error() {
    let _guard = serial_lock();
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    let open = unsafe { public_open() }.expect("open");
    let dev = open.device;

    let err = create_cs_module_and_pipeline(
        &dev,
        "@compute @workgroup_size(1) fn custom_entry() {}",
        "custom_entry",
        "custom",
        &[],
    )
    .unwrap_err();
    assert!(
        matches!(err, hal::PipelineError::Linkage(_, _)),
        "missing DKSH surfaces Linkage error: {err:?}"
    );
    assert_eq!(state().lock().shader_init_calls, 0);

    drop(dev);
    drop(open.queue);
    assert_no_leaks();
}

pub(super) fn texture_desc(usage: wgt::TextureUses) -> hal::TextureDescriptor<'static> {
    hal::TextureDescriptor {
        label: Some("e2e-tex"),
        size: wgt::Extent3d {
            width: 128,
            height: 128,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgt::TextureDimension::D2,
        format: wgt::TextureFormat::Rgba8Unorm,
        usage,
        memory_flags: wgpu_hal::MemoryFlags::empty(),
        texture_binding_view_dimension: Some(wgt::TextureViewDimension::D2),
        view_formats: Vec::new(),
    }
}

#[test]
fn small_images_share_disjoint_ranges_and_reuse_only_retired_pages() {
    use hal::Device as _;

    let _guard = serial_lock();
    // SAFETY: The mock device retains each texture until its explicit destruction; there are no submissions.
    unsafe {
        let open = public_open().unwrap();
        let dev = &open.device;
        let desc = texture_desc(wgt::TextureUses::RESOURCE);
        let mut textures = Vec::new();
        for _ in 0..5 {
            textures.push(dev.create_texture(&desc).unwrap());
        }
        let ranges = state().lock().image_ranges.clone();
        let ranges = &ranges[ranges.len() - 5..];
        let block = ranges[0].0;
        for (i, range) in ranges[..4].iter().enumerate() {
            assert_eq!(*range, (block, i as u32 * 65536));
        }
        assert_ne!(ranges[4].0, block);
        dev.destroy_texture(textures.remove(1));
        assert!(state().lock().live_blocks.contains_key(&block));
        textures.push(dev.create_texture(&desc).unwrap());
        assert_eq!(state().lock().image_ranges.last(), Some(&ranges[1]));
        for texture in textures {
            dev.destroy_texture(texture);
        }
        assert!(!state().lock().live_blocks.contains_key(&block));
    }
    assert_no_leaks();
}

fn view_desc(usage: wgt::TextureUses) -> hal::TextureViewDescriptor<'static> {
    hal::TextureViewDescriptor {
        label: Some("e2e-view"),
        format: wgt::TextureFormat::Rgba8Unorm,
        dimension: wgt::TextureViewDimension::D2,
        usage,
        range: wgt::ImageSubresourceRange {
            aspect: wgt::TextureAspect::All,
            base_mip_level: 0,
            mip_level_count: Some(1),
            base_array_layer: 0,
            array_layer_count: Some(1),
        },
        swizzle: wgt::TextureComponentSwizzle::default(),
    }
}

#[test]
fn command_stream_public_hal_records_isolated_lists_discards_and_submits() {
    let _guard = serial_lock();
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    let open = unsafe { public_open() }.expect("open");
    let dev = open.device;
    let queue = open.queue;

    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    unsafe {
        use hal::CommandEncoder as _;
        use hal::Device as _;
        use hal::Queue as _;

        let src_tex = dev
            .create_texture(&texture_desc(
                wgt::TextureUses::COPY_SRC | wgt::TextureUses::COLOR_TARGET,
            ))
            .unwrap();
        let dst_tex = dev
            .create_texture(&texture_desc(
                wgt::TextureUses::COLOR_TARGET | wgt::TextureUses::RESOURCE,
            ))
            .unwrap();
        let src_view = dev
            .create_texture_view(
                &src_tex,
                &view_desc(wgt::TextureUses::COLOR_TARGET | wgt::TextureUses::RESOURCE),
            )
            .unwrap();
        let dst_view = dev
            .create_texture_view(&dst_tex, &view_desc(wgt::TextureUses::COLOR_TARGET))
            .unwrap();
        let (buf, _) = dev
            .create_buffer(&hal::BufferDescriptor {
                label: Some("b"),
                size: 8192,
                usage: wgt::BufferUses::COPY_SRC | wgt::BufferUses::COPY_DST,
                memory_flags: wgpu_hal::MemoryFlags::empty(),
            })
            .unwrap();

        let mut enc = dev
            .create_command_encoder(&hal::CommandEncoderDescriptor {
                label: None,
                queue: &queue,
            })
            .unwrap();
        enc.begin_encoding(Some("rp")).unwrap();
        let color_atts = [Some(hal::ColorAttachment {
            target: hal::Attachment {
                view: &dst_view,
                usage: wgt::TextureUses::COLOR_TARGET,
            },
            depth_slice: None,
            resolve_target: None,
            ops: hal::AttachmentOps::LOAD_CLEAR,
            clear_value: wgt::Color {
                r: 1.0,
                g: 0.5,
                b: 0.25,
                a: 1.0,
            },
        })];
        enc.begin_render_pass(&hal::RenderPassDescriptor {
            label: Some("rp"),
            extent: wgt::Extent3d {
                width: 128,
                height: 128,
                depth_or_array_layers: 1,
            },
            sample_count: 1,
            color_attachments: &color_atts,
            depth_stencil_attachment: None,
            multiview_mask: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        })
        .unwrap();
        enc.end_render_pass();
        enc.clear_buffer(&buf, 0..1024);
        enc.copy_buffer_to_buffer(
            &buf,
            &buf,
            std::iter::once(hal::BufferCopy {
                src_offset: 0,
                dst_offset: 1024,
                size: wgt::BufferSize::new(512).unwrap(),
            }),
        );
        for i in 0..700u32 {
            enc.set_viewport(
                &hal::Rect {
                    x: (i % 10) as f32,
                    y: 0.0,
                    w: 128.0,
                    h: 128.0,
                },
                0.0..1.0,
            );
        }
        let cmd = enc.end_encoding().unwrap();
        assert_eq!(state().lock().finished_lists.len(), 1);

        enc.begin_encoding(Some("discard")).unwrap();
        enc.set_viewport(
            &hal::Rect {
                x: 0.0,
                y: 0.0,
                w: 10.0,
                h: 10.0,
            },
            0.0..1.0,
        );
        enc.discard_encoding();
        let submitted_before = state().lock().submitted_lists.len();
        let empty_cmd = enc.end_encoding().unwrap();
        let f_discard = dev.create_fence().unwrap();
        queue.submit(&[&empty_cmd], &[], (&f_discard, 99)).unwrap();
        dev.destroy_fence(f_discard);
        assert_eq!(
            state().lock().submitted_lists.len(),
            submitted_before,
            "discard_encoding produces zero lists to submit"
        );
        assert!(state().lock().submitted_lists.iter().all(|&l| l != 0));

        let fence = dev.create_fence().unwrap();
        queue.submit(&[&cmd], &[], (&fence, 1)).unwrap();
        {
            let g = state().lock();
            assert_eq!(g.submitted_lists.len(), submitted_before + 1);
            assert_eq!(g.clear_color_calls, 1);
            assert!(g.copy_buffer_sizes.contains(&512));
        }

        dev.destroy_fence(fence);
        drop(cmd);
        drop(enc);
        dev.destroy_buffer(buf);
        dev.destroy_texture_view(src_view);
        dev.destroy_texture_view(dst_view);
        dev.destroy_texture(src_tex);
        dev.destroy_texture(dst_tex);
    }
    drop(queue);
    drop(dev);
    assert_no_leaks();
}

#[test]
fn queue_and_dummy_rt_public_trait_fault_paths_surface_errors_without_leaks() {
    let _guard = serial_lock();
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    let open = unsafe { public_open() }.expect("open");
    let dev = open.device;
    let queue = open.queue;

    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    unsafe {
        use hal::CommandEncoder as _;
        use hal::Device as _;
        use hal::Queue as _;

        let (buf, _) = dev
            .create_buffer(&hal::BufferDescriptor {
                label: None,
                size: 8192,
                usage: wgt::BufferUses::COPY_DST,
                memory_flags: wgpu_hal::MemoryFlags::empty(),
            })
            .unwrap();
        let mut enc = dev
            .create_command_encoder(&hal::CommandEncoderDescriptor {
                label: None,
                queue: &queue,
            })
            .unwrap();
        enc.begin_encoding(Some("e")).unwrap();
        for _ in 0..700 {
            enc.clear_buffer(&buf, 0..8);
        }
        let cmd = enc.end_encoding().unwrap();
        let f = dev.create_fence().unwrap();

        state().lock().queue_error_state = true;
        assert!(matches!(
            queue.submit(&[&cmd], &[], (&f, 1)),
            Err(hal::DeviceError::Lost)
        ));
        assert_eq!(state().lock().submitted_lists.len(), 0);
        state().lock().queue_error_state = false;

        state().lock().fence_done_times = 0;
        for i in 0..20u64 {
            let _ = queue.submit(&[&cmd], &[], (&f, 10 + i));
        }
        enc.begin_encoding(Some("in-flight-1")).unwrap();
        enc.clear_buffer(&buf, 0..4096);
        let frame1 = enc.end_encoding().unwrap();
        state().lock().fence_done_times = 0;
        queue.submit(&[&frame1], &[], (&f, 400)).unwrap();
        let frame1_blocks: Vec<usize> = {
            let g = state().lock();
            let list = *g.submitted_lists.last().unwrap();
            g.list_mem_blocks.get(&list).unwrap().clone()
        };
        assert!(!frame1_blocks.is_empty());
        for i in 0..4u64 {
            enc.begin_encoding(Some("in-flight-next")).unwrap();
            for v in 0..20u32 {
                enc.set_viewport(
                    &hal::Rect {
                        x: v as f32,
                        y: 0.0,
                        w: 16.0,
                        h: 16.0,
                    },
                    0.0..1.0,
                );
            }
            let cmd2 = enc.end_encoding().unwrap();
            let f2 = dev.create_fence().unwrap();
            queue.submit(&[&cmd2], &[], (&f2, 500 + i)).unwrap();
            enc.begin_encoding(Some("discard")).unwrap();
            enc.set_scissor_rect(&hal::Rect { x: 0, y: 0, w: 8, h: 8 });
            enc.discard_encoding();
            enc.reset_all(std::iter::empty());
            drop(cmd2);
            dev.destroy_fence(f2);
            let live = &state().lock().live_blocks;
            assert!(
                frame1_blocks.iter().all(|b| live.contains_key(b)),
                "in-flight command block released while GPU unfinished"
            );
        }
        drop(frame1);
        assert!(!state().lock().double_destroy);
        queue.wait_for_idle().unwrap();
        let calls_after_idle = state().lock().mem_block_calls.len();
        let mut recycler = dev
            .create_command_encoder(&hal::CommandEncoderDescriptor {
                label: None,
                queue: &queue,
            })
            .unwrap();
        recycler.begin_encoding(Some("after-idle")).unwrap();
        recycler.clear_buffer(&buf, 0..64);
        let recycled = recycler.end_encoding().unwrap();
        assert_eq!(
            state().lock().mem_block_calls.len(),
            calls_after_idle,
            "idle-retired recordings are recycled instead of freed"
        );
        assert!(
            frame1_blocks
                .iter()
                .any(|b| state().lock().list_mem_blocks.values().flatten().any(|k| k == b)),
            "the recycled encoder records into the retired command block"
        );
        drop(recycled);
        drop(recycler);

        enc.begin_encoding(Some("null-rt")).unwrap();
        let next_call = state().lock().mem_block_calls.len();
        state().lock().fail_alloc_at = Some(next_call);
        let atts: [Option<hal::ColorAttachment<'_, <Api as hal::Api>::TextureView>>; 1] = [None];
        let res = enc.begin_render_pass(&hal::RenderPassDescriptor {
            label: Some("dummy"),
            extent: wgt::Extent3d {
                width: 256,
                height: 256,
                depth_or_array_layers: 1,
            },
            sample_count: 1,
            color_attachments: &atts,
            depth_stencil_attachment: None,
            multiview_mask: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        assert_eq!(res.err(), Some(hal::DeviceError::OutOfMemory));
        state().lock().fail_alloc_at = None;
        enc.discard_encoding();

        drop(cmd);
        drop(enc);
        dev.destroy_fence(f);
        dev.destroy_buffer(buf);
    }
    drop(queue);
    drop(dev);
    assert_no_leaks();
}

#[test]
fn device_cb_alloc_free_aligns_and_reports_out_of_memory_without_corruption() {
    let _guard = serial_lock();
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    let open = unsafe { public_open() }.expect("open");
    let (alloc, free, user) = {
        let g = state().lock();
        (g.device_alloc, g.device_free, g.device_user as *mut c_void)
    };
    let alloc = alloc.expect("deko3d device registers custom cbAlloc");
    let free = free.expect("deko3d device registers custom cbFree");

    // SAFETY: callbacks are live device maker function pointers; ptr is checked per call and freed once.
    unsafe {
        for (size, align) in [(1usize, 1usize), (17, 16), (12345, 4096), (65537, 256), (100000, 64)] {
            let mut ptr: *mut c_void = core::ptr::null_mut();
            let rc = alloc(user, align, size, &mut ptr);
            assert_eq!(rc, DkResult::DkResult_Success);
            assert!(!ptr.is_null());
            assert_eq!((ptr as usize) % align, 0, "allocation alignment mismatch");
            std::ptr::write_bytes(ptr.cast::<u8>(), 0x5a, size);
            free(user, ptr);
        }

        free(user, core::ptr::null_mut());

        let mut failed: *mut c_void = core::ptr::null_mut();
        assert_eq!(
            alloc(user, 4096, usize::MAX - 8, &mut failed),
            DkResult::DkResult_OutOfMemory
        );
        assert!(failed.is_null(), "failed allocation must leave null out pointer");
        assert!(
            !std::path::Path::new("sdmc:").exists(),
            "host tests must not create sdmc paths"
        );

        let mut after: *mut c_void = core::ptr::null_mut();
        assert_eq!(alloc(user, 4096, 8192, &mut after), DkResult::DkResult_Success);
        assert!(!after.is_null());
        assert_eq!((after as usize) % 4096, 0);
        free(user, after);
    }

    drop(open.queue);
    drop(open.device);
    assert_no_leaks();
}

fn invoke_recorded_add_mem(cmd: DkCmdBuf, min_size: usize) {
    let entry = {
        let g = state().lock();
        g.cmd_callbacks.get(&(cmd as usize)).copied()
    };
    let (user, cb) = entry.expect("mock command buffer callback recorded");
    let cb = cb.expect("cbAddMem installed on Recording cmdbuf");
    // SAFETY: user is the callback pointer registered for this live command buffer and its owner is alive.
    unsafe { cb(user as *mut c_void, cmd, min_size) };
}

pub(super) fn buffer_desc(label: &'static str, size: u64) -> hal::BufferDescriptor<'static> {
    hal::BufferDescriptor {
        label: Some(label),
        size,
        usage: wgt::BufferUses::MAP_WRITE | wgt::BufferUses::COPY_SRC,
        memory_flags: wgpu_hal::MemoryFlags::TRANSIENT,
    }
}

#[test]
fn pooled_buffers_reuse_chunks_trim_idle_slabs_and_do_not_overlap() {
    let _guard = serial_lock();
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    let open = unsafe { public_open() }.expect("open");
    let dev = open.device;
    let queue = open.queue;

    // SAFETY: buffers are created/destroyed through the public HAL device contract and only mapped while owned.
    unsafe {
        use hal::Device as _;

        let startup_calls = state().lock().mem_block_calls.len();
        let small_a = dev.create_buffer(&buffer_desc("small-a", 256)).unwrap().0;
        let small_slabs: Vec<u32> = state().lock().mem_block_calls[startup_calls..].to_vec();
        assert!(!small_slabs.is_empty());
        assert!(
            small_slabs.iter().all(|&size| size <= 64 * 1024),
            "256-byte chunk must come from a small slab, not a 4 MiB slab: {small_slabs:?}"
        );
        dev.destroy_buffer(small_a);

        let calls_after_free = state().lock().mem_block_calls.len();
        let small_b = dev.create_buffer(&buffer_desc("small-b", 256)).unwrap().0;
        assert_eq!(
            state().lock().mem_block_calls.len(),
            calls_after_free,
            "freed small chunk is reused without a new memblock"
        );
        dev.destroy_buffer(small_b);

        let size = 300_000u64;
        let mut bufs = Vec::new();
        for _ in 0..24 {
            bufs.push(dev.create_buffer(&buffer_desc("sub", size)).unwrap().0);
        }
        for (index, buf) in bufs.iter().enumerate() {
            let mapping = dev.map_buffer(buf, 0..size).unwrap();
            let slice = core::slice::from_raw_parts_mut(mapping.ptr.as_ptr(), size as usize);
            for byte in slice.iter_mut().step_by(997) {
                *byte = (index + 1) as u8;
            }
            slice[0] = (index + 1) as u8;
            slice[size as usize - 1] = (index + 1) as u8;
            dev.unmap_buffer(buf);
        }
        for (index, buf) in bufs.iter().enumerate() {
            let mapping = dev.map_buffer(buf, 0..size).unwrap();
            let slice = core::slice::from_raw_parts(mapping.ptr.as_ptr(), size as usize);
            for offset in (0..size as usize).step_by(997) {
                assert_eq!(slice[offset], (index + 1) as u8, "overlapping pooled suballocation");
            }
            assert_eq!(slice[0], (index + 1) as u8);
            assert_eq!(slice[size as usize - 1], (index + 1) as u8);
            dev.unmap_buffer(buf);
        }
        for buf in bufs {
            dev.destroy_buffer(buf);
        }

        drop(dev);
        drop(queue);
    }
    assert_no_leaks();
}

#[test]
fn pooled_large_slabs_reuse_and_trim_to_idle_budget() {
    let _guard = serial_lock();
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    let open = unsafe { public_open() }.expect("open");
    let dev = open.device;
    let queue = open.queue;

    // SAFETY: buffers are created and destroyed through the public HAL device contract.
    unsafe {
        use hal::Device as _;

        let destroyed_before = state().lock().destroyed_blocks.len();
        let startup_blocks = state().lock().live_blocks.len();
        let mut large = Vec::new();
        for _ in 0..24 {
            large.push(dev.create_buffer(&buffer_desc("large", 4 * 1024 * 1024)).unwrap().0);
        }
        assert_eq!(state().lock().live_blocks.len(), startup_blocks + 24);
        for buf in large {
            dev.destroy_buffer(buf);
        }
        {
            let g = state().lock();
            let idle_slabs_kept = g.live_blocks.len() - startup_blocks;
            assert_eq!(
                idle_slabs_kept, 8,
                "idle slabs trimmed down to the 32 MiB budget of eight 4 MiB slabs"
            );
            assert_eq!(
                g.destroyed_blocks.len() - destroyed_before,
                16,
                "16 excess idle slabs returned to the heap before device drop"
            );
        }

        let calls_after_trim = state().lock().mem_block_calls.len();
        for _ in 0..4 {
            let b = dev
                .create_buffer(&buffer_desc("reuse-large", 4 * 1024 * 1024))
                .unwrap()
                .0;
            dev.destroy_buffer(b);
        }
        assert_eq!(
            state().lock().mem_block_calls.len(),
            calls_after_trim,
            "retained idle slabs are reused for large buffers"
        );

        drop(dev);
        drop(queue);
    }
    assert_no_leaks();
}

#[test]
fn dedicated_slabs_over_half_the_idle_budget_are_released_with_their_last_chunk() {
    let _guard = serial_lock();
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    let open = unsafe { public_open() }.expect("open");
    let dev = open.device;
    let queue = open.queue;

    // SAFETY: buffers are created and destroyed through the public HAL device contract.
    unsafe {
        use hal::Device as _;

        let destroyed_before = state().lock().destroyed_blocks.len();
        let startup_blocks = state().lock().live_blocks.len();
        let mut tables = Vec::new();
        for _ in 0..2 {
            tables.push(
                dev.create_buffer(&buffer_desc("resample-map", 14 * 1024 * 1024 + 512 * 1024))
                    .unwrap()
                    .0,
            );
        }
        let with_tables = state().lock().live_blocks.len();
        assert_eq!(
            with_tables,
            startup_blocks + 2,
            "each 14.5 MiB table rounds to its own 16 MiB slab"
        );
        for buf in tables {
            dev.destroy_buffer(buf);
        }
        {
            let g = state().lock();
            assert_eq!(
                g.live_blocks.len(),
                startup_blocks,
                "a 16 MiB dedicated slab is not kept idle"
            );
            assert_eq!(
                g.destroyed_blocks.len() - destroyed_before,
                2,
                "both slabs returned to the heap"
            );
        }

        let b = dev.create_buffer(&buffer_desc("readback", 3_600_000)).unwrap().0;
        dev.destroy_buffer(b);
        let idle_slabs = state().lock().live_blocks.len() - startup_blocks;
        assert_eq!(idle_slabs, 1, "a 4 MiB dedicated slab still stays idle for reuse");

        drop(dev);
        drop(queue);
    }
    assert_no_leaks();
}

#[test]
fn finished_command_buffer_userdata_remains_valid_for_late_add_mem() {
    let _guard = serial_lock();
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    let open = unsafe { public_open() }.expect("open");
    let dev = open.device;
    let queue = open.queue;

    // SAFETY: encoder and command buffer are used through the public HAL command lifecycle.
    unsafe {
        use hal::CommandEncoder as _;
        use hal::Device as _;

        let buf = dev.create_buffer(&buffer_desc("holder", 8192)).unwrap().0;
        let baseline_live = state().lock().live_blocks.len();
        let mut enc = dev
            .create_command_encoder(&hal::CommandEncoderDescriptor {
                label: Some("cmd"),
                queue: &queue,
            })
            .unwrap();
        enc.begin_encoding(Some("main")).unwrap();
        enc.clear_buffer(&buf, 0..1024);
        let cmd = enc.end_encoding().unwrap();

        let cmd_ptr = state().lock().last_finished_cmd as DkCmdBuf;
        assert!(!cmd_ptr.is_null());
        assert!(state().lock().cmd_callbacks.contains_key(&(cmd_ptr as usize)));

        let before_late = state().lock().live_blocks.len();
        invoke_recorded_add_mem(cmd_ptr, 65536);
        assert_eq!(
            state().lock().live_blocks.len(),
            before_late + 1,
            "late cbAddMem allocates a fresh 256 KiB command block"
        );
        assert_eq!(state().lock().mem_block_calls.last().copied(), Some(256 * 1024));

        drop(cmd);
        assert_eq!(
            state().lock().live_blocks.len(),
            before_late - 1,
            "drop(CommandBuffer) frees both its initial and late command blocks from the same Recording"
        );
        assert!(!state().lock().cmd_callbacks.contains_key(&(cmd_ptr as usize)));

        drop(enc);
        assert_eq!(
            state().lock().live_blocks.len(),
            baseline_live,
            "encoder replacement recording frees its own block on drop"
        );
        dev.destroy_buffer(buf);
        drop(queue);
        drop(dev);
    }
    assert_no_leaks();
}

#[test]
fn command_encoder_discard_and_reset_reuse_backing_cmdbuf_without_churn() {
    let _guard = serial_lock();
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    let open = unsafe { public_open() }.expect("open");
    let dev = open.device;
    let queue = open.queue;

    // SAFETY: encoder and buffer are used through the public HAL command lifecycle.
    unsafe {
        use hal::CommandEncoder as _;
        use hal::Device as _;

        let buf = dev.create_buffer(&buffer_desc("enc-buf", 8192)).unwrap().0;
        let mut enc = dev
            .create_command_encoder(&hal::CommandEncoderDescriptor {
                label: Some("reuser"),
                queue: &queue,
            })
            .unwrap();
        let base_creates = state().lock().total_cmd_create;

        for _ in 0..10 {
            enc.begin_encoding(Some("a")).unwrap();
            enc.clear_buffer(&buf, 0..64);
            enc.discard_encoding();
            enc.begin_encoding(Some("b")).unwrap();
            enc.clear_buffer(&buf, 0..64);
            enc.reset_all(std::iter::empty());
        }
        assert_eq!(
            state().lock().total_cmd_create,
            base_creates,
            "discard_encoding and reset_all must reuse existing command buffer without new allocations"
        );

        enc.begin_encoding(Some("final")).unwrap();
        enc.clear_buffer(&buf, 0..64);
        let cmd = enc.end_encoding().unwrap();
        assert_eq!(
            state().lock().total_cmd_create,
            base_creates,
            "end_encoding allocates no replacement cmdbuf until next begin_encoding"
        );

        drop(cmd);
        drop(enc);
        dev.destroy_buffer(buf);
        drop(queue);
        drop(dev);
    }
    assert_no_leaks();
}

#[test]
fn retired_recordings_are_recycled_once_their_fence_completes() {
    let _guard = serial_lock();
    state().lock().fence_done_times = u32::MAX;
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    let open = unsafe { public_open() }.expect("open");
    let dev = open.device;
    let queue = open.queue;

    // SAFETY: encoders, buffers and fences are driven through the public HAL queue lifecycle.
    unsafe {
        use hal::CommandEncoder as _;
        use hal::Device as _;
        use hal::Queue as _;

        let buf = dev.create_buffer(&buffer_desc("pool-buf", 8192)).unwrap().0;
        let fence = dev.create_fence().unwrap();
        let base_creates = state().lock().total_cmd_create;
        let base_blocks = state().lock().mem_block_calls.len();
        for round in 0..4u64 {
            let mut enc = dev
                .create_command_encoder(&hal::CommandEncoderDescriptor {
                    label: Some("frame"),
                    queue: &queue,
                })
                .unwrap();
            enc.begin_encoding(Some("frame")).unwrap();
            enc.clear_buffer(&buf, 0..64);
            let cmd = enc.end_encoding().unwrap();
            queue.submit(&[&cmd], &[], (&fence, 10 + round)).unwrap();
            drop(cmd);
            drop(enc);
        }
        {
            let g = state().lock();
            assert_eq!(
                g.total_cmd_create,
                base_creates + 2,
                "the first two frames allocate; later frames recycle recordings retired by the fence reclaim"
            );
            assert_eq!(
                g.mem_block_calls.len(),
                base_blocks + 2,
                "recycled recordings keep their attached command memory"
            );
        }
        dev.destroy_fence(fence);
        dev.destroy_buffer(buf);
    }
    drop(queue);
    drop(dev);
    assert_no_leaks();
}

#[test]
fn upload_buffers_are_cpu_cached_and_flush_on_unmap_while_readbacks_stay_uncached() {
    let _guard = serial_lock();
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    let open = unsafe { public_open() }.expect("open");
    let dev = open.device;

    // SAFETY: buffers are mapped and flushed through the public HAL device contract.
    unsafe {
        use hal::Device as _;

        let startup_calls = state().lock().block_events.len();
        let (upload, _) = dev.create_buffer(&buffer_desc("upload", 4096)).unwrap();
        let (readback, _) = dev
            .create_buffer(&hal::BufferDescriptor {
                label: Some("readback"),
                size: 4096,
                usage: wgt::BufferUses::COPY_DST | wgt::BufferUses::MAP_READ,
                memory_flags: wgpu_hal::MemoryFlags::empty(),
            })
            .unwrap();
        let mapping = dev.map_buffer(&upload, 0..4096).unwrap();
        assert!(!mapping.is_coherent, "CPU-written buffers report non-coherent mappings");
        dev.flush_mapped_ranges(&upload, std::iter::once(hal::MemoryRange { start: 256, end: 512 }));
        dev.unmap_buffer(&upload);
        let read = dev.map_buffer(&readback, 0..4096).unwrap();
        assert!(
            read.is_coherent,
            "CPU-read buffers stay uncached because deko3d has no CPU cache invalidate"
        );
        dev.unmap_buffer(&readback);
        {
            let g = state().lock();
            let flags: Vec<u32> = g.block_events[startup_calls..].iter().map(|(_, f)| *f).collect();
            assert!(
                flags
                    .iter()
                    .any(|f| f & euphoria_switch::deko3d::ffi::DkMemBlockFlags_CpuCached != 0)
            );
            assert!(
                flags
                    .iter()
                    .any(|f| f & euphoria_switch::deko3d::ffi::DkMemBlockFlags_CpuUncached != 0)
            );
            assert_eq!(g.cache_flushes.len(), 1);
            assert!(
                g.cache_flushes
                    .iter()
                    .all(|&(_, off, size, live)| off == 256 && size == 256 && live)
            );
        }
        dev.destroy_buffer(upload);
        dev.destroy_buffer(readback);
    }
    drop(open.queue);
    drop(dev);
    assert_no_leaks();
}

#[test]
fn targeted_graphics_barriers_coalesce_without_l2_sysmem_flush() {
    let _guard = serial_lock();
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    let open = unsafe { public_open() }.expect("open");
    let dev = open.device;
    let queue = open.queue;

    // SAFETY: texture and encoder barriers use valid public HAL state transitions.
    unsafe {
        use hal::CommandEncoder as _;
        use hal::Device as _;

        let tex = dev
            .create_texture(&texture_desc(
                wgt::TextureUses::COLOR_TARGET | wgt::TextureUses::RESOURCE,
            ))
            .unwrap();
        let base_barriers = state().lock().barrier_log.len();
        let mut enc = dev
            .create_command_encoder(&hal::CommandEncoderDescriptor {
                label: Some("barriers"),
                queue: &queue,
            })
            .unwrap();
        enc.begin_encoding(Some("bp")).unwrap();
        let barriers = [
            hal::TextureBarrier {
                texture: &tex,
                usage: hal::StateTransition {
                    from: wgt::TextureUses::COLOR_TARGET,
                    to: wgt::TextureUses::RESOURCE,
                },
                queue_family_ownership_transfer: None,
                range: wgt::ImageSubresourceRange::default(),
            },
            hal::TextureBarrier {
                texture: &tex,
                usage: hal::StateTransition {
                    from: wgt::TextureUses::COLOR_TARGET,
                    to: wgt::TextureUses::RESOURCE,
                },
                queue_family_ownership_transfer: None,
                range: wgt::ImageSubresourceRange::default(),
            },
        ];
        enc.transition_textures(barriers.into_iter());
        let cmd = enc.end_encoding().unwrap();

        let log = state().lock().barrier_log[base_barriers..].to_vec();
        assert!(!log.is_empty(), "end_encoding flushes merged pending barrier");
        assert!(
            log.iter()
                .all(|(_, flags)| flags & euphoria_switch::deko3d::ffi::DkInvalidateFlags_L2Cache == 0),
            "graphics texture transitions must not flush/invalidate L2 sysmem: {log:?}"
        );
        assert!(
            log.iter().all(|(mode, _)| *mode != DkBarrier::DkBarrier_Full),
            "graphics texture transitions should avoid DkBarrier_Full GPFIFO splits: {log:?}"
        );
        assert!(
            log.iter().any(|(mode, flags)| *mode == DkBarrier::DkBarrier_Fragments
                && flags & euphoria_switch::deko3d::ffi::DkInvalidateFlags_Image != 0),
            "expected coalesced Fragments image-invalidate barrier, got {log:?}"
        );

        drop(cmd);
        drop(enc);
        dev.destroy_texture(tex);
        drop(queue);
        drop(dev);
    }
    assert_no_leaks();
}

type RenderBundle = (
    <Api as hal::Api>::RenderPipeline,
    <Api as hal::Api>::PipelineLayout,
    <Api as hal::Api>::BindGroupLayout,
    <Api as hal::Api>::ShaderModule,
);

fn create_render_module_and_pipeline(
    dev: &<Api as hal::Api>::Device,
    program: yu_shader::plan::Program,
    label: &str,
    src_mode: Option<u32>,
    vertex_buffers: &[Option<hal::VertexBufferLayout<'_>>],
) -> Result<RenderBundle, hal::PipelineError> {
    let spec = yu_shader::plan::program_spec(program);
    let parsed = naga::front::wgsl::parse_str(spec.wgsl).unwrap();
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&parsed)
        .unwrap();
    let fragment = yu_shader::plan::render_stage(program, naga::ShaderStage::Fragment, src_mode).unwrap();
    let mut constants = naga::back::PipelineConstants::default();
    for &(name, value) in fragment.constants {
        constants.insert(name.into(), value);
    }
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    unsafe {
        use hal::Device as _;

        let module = dev
            .create_shader_module(
                &hal::ShaderModuleDescriptor {
                    label: Some(label),
                    runtime_checks: wgt::ShaderRuntimeChecks::unchecked(),
                },
                hal::ShaderInput::Naga(hal::NagaShader {
                    module: std::borrow::Cow::Owned(parsed),
                    info,
                    debug_source: None,
                }),
            )
            .unwrap();
        let groups = (spec.groups)();
        let bgl = dev
            .create_bind_group_layout(&hal::BindGroupLayoutDescriptor {
                label: None,
                flags: hal::BindGroupLayoutFlags::empty(),
                entries: &groups[0],
            })
            .unwrap();
        let bl = [Some(&bgl)];
        let pl = dev
            .create_pipeline_layout(&hal::PipelineLayoutDescriptor {
                label: None,
                flags: hal::PipelineLayoutFlags::empty(),
                bind_group_layouts: &bl,
                immediate_size: 0,
            })
            .unwrap();
        let vertex_stage = hal::ProgrammableStage {
            module: &module,
            entry_point: "vs_main",
            constants: &constants,
            zero_initialize_workgroup_memory: false,
        };
        let fragment_stage = hal::ProgrammableStage {
            module: &module,
            entry_point: "fs_main",
            constants: &constants,
            zero_initialize_workgroup_memory: false,
        };
        let desc: hal::RenderPipelineDescriptor<'_, _, _, euphoria_switch::deko3d::Resource> =
            hal::RenderPipelineDescriptor {
                label: Some(label),
                layout: &pl,
                vertex_processor: hal::VertexProcessor::Standard {
                    vertex_buffers,
                    vertex_stage,
                },
                primitive: wgt::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgt::MultisampleState::default(),
                fragment_stage: Some(fragment_stage),
                color_targets: &[Some(wgt::ColorTargetState {
                    format: wgt::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgt::ColorWrites::ALL,
                })],
                multiview_mask: None,
                cache: None,
            };
        dev.create_render_pipeline(&desc).map(|pipe| (pipe, pl, bgl, module))
    }
}

#[test]
fn pipeline_switch_to_new_sampled_units_rebinds_textures() {
    let _guard = serial_lock();
    // SAFETY: mock test harness maintains valid backing memory and handle invariants for FFI calls.
    let open = unsafe { public_open() }.expect("open");
    let dev = open.device;
    let queue = open.queue;

    // SAFETY: pipelines, bind group and encoder state use the public HAL contracts with mock FFI.
    unsafe {
        use hal::CommandEncoder as _;
        use hal::Device as _;

        let quad_vertices = hal::VertexBufferLayout {
            array_stride: yu_shader::layouts::VERTEX_STRIDE,
            step_mode: wgt::VertexStepMode::Vertex,
            attributes: &yu_shader::layouts::VERTEX_ATTRIBUTES,
        };
        let (quad, quad_pl, quad_bgl, quad_module) = create_render_module_and_pipeline(
            &dev,
            yu_shader::plan::Program::Quad,
            "quad",
            Some(0),
            &[Some(quad_vertices)],
        )
        .expect("quad pipeline compiles from DKSH");
        let (merge, merge_pl, merge_bgl, merge_module) =
            create_render_module_and_pipeline(&dev, yu_shader::plan::Program::Merge, "merge", None, &[])
                .expect("merge pipeline compiles from DKSH");

        let lower = dev.create_texture(&texture_desc(wgt::TextureUses::RESOURCE)).unwrap();
        let upper = dev.create_texture(&texture_desc(wgt::TextureUses::RESOURCE)).unwrap();
        let lower_view = dev
            .create_texture_view(&lower, &view_desc(wgt::TextureUses::RESOURCE))
            .unwrap();
        let upper_view = dev
            .create_texture_view(&upper, &view_desc(wgt::TextureUses::RESOURCE))
            .unwrap();
        let (params, _) = dev
            .create_buffer(&hal::BufferDescriptor {
                label: Some("merge params"),
                size: 256,
                usage: wgt::BufferUses::UNIFORM,
                memory_flags: wgpu_hal::MemoryFlags::empty(),
            })
            .unwrap();
        let buffers = [hal::BufferBinding::new_unchecked(
            &params,
            0,
            wgt::BufferSize::new(256).unwrap(),
        )];
        let textures = [
            hal::TextureBinding {
                view: &lower_view,
                usage: wgt::TextureUses::RESOURCE,
            },
            hal::TextureBinding {
                view: &upper_view,
                usage: wgt::TextureUses::RESOURCE,
            },
        ];
        let merge_group = dev
            .create_bind_group(&hal::BindGroupDescriptor {
                label: Some("merge group"),
                layout: &merge_bgl,
                buffers: &buffers,
                samplers: &[],
                textures: &textures,
                entries: &[
                    hal::BindGroupEntry {
                        binding: 0,
                        resource_index: 0,
                        count: 0,
                    },
                    hal::BindGroupEntry {
                        binding: 1,
                        resource_index: 1,
                        count: 0,
                    },
                    hal::BindGroupEntry {
                        binding: 2,
                        resource_index: 0,
                        count: 0,
                    },
                ],
                acceleration_structures: &[],
                external_textures: &[],
            })
            .unwrap();

        let mut enc = dev
            .create_command_encoder(&hal::CommandEncoderDescriptor {
                label: None,
                queue: &queue,
            })
            .unwrap();
        enc.begin_encoding(Some("rebind")).unwrap();
        let atts: [Option<hal::ColorAttachment<'_, <Api as hal::Api>::TextureView>>; 1] = [None];
        enc.begin_render_pass(&hal::RenderPassDescriptor {
            label: Some("rebind"),
            extent: wgt::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            sample_count: 1,
            color_attachments: &atts,
            depth_stencil_attachment: None,
            multiview_mask: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        })
        .unwrap();

        enc.set_render_pipeline(&merge);
        enc.set_bind_group(&merge_pl, 0, &merge_group, &[]);
        enc.draw(0, 3, 0, 1);
        {
            let binds = state().lock().texture_binds.clone();
            assert!(
                binds.contains(&(DkStage::DkStage_Fragment, 0, 2)),
                "merge binds units 0 and 1 in one run: {binds:?}"
            );
        }
        enc.set_render_pipeline(&quad);
        enc.draw(0, 3, 0, 1);
        enc.set_render_pipeline(&merge);
        let before = state().lock().texture_binds.len();
        enc.draw(0, 3, 0, 1);
        let rebound = state().lock().texture_binds[before..].to_vec();
        assert!(
            rebound.contains(&(DkStage::DkStage_Fragment, 0, 2)),
            "switching back to a pipeline that samples unit 1 must rebind it: {rebound:?}"
        );
        enc.end_render_pass();
        let cmd = enc.end_encoding().unwrap();

        drop(cmd);
        drop(enc);
        dev.destroy_bind_group(merge_group);
        dev.destroy_render_pipeline(quad);
        dev.destroy_render_pipeline(merge);
        dev.destroy_pipeline_layout(quad_pl);
        dev.destroy_pipeline_layout(merge_pl);
        dev.destroy_bind_group_layout(quad_bgl);
        dev.destroy_bind_group_layout(merge_bgl);
        dev.destroy_shader_module(quad_module);
        dev.destroy_shader_module(merge_module);
        dev.destroy_texture_view(lower_view);
        dev.destroy_texture_view(upper_view);
        dev.destroy_texture(lower);
        dev.destroy_texture(upper);
        dev.destroy_buffer(params);
        drop(queue);
        drop(dev);
    }
    assert_no_leaks();
}
