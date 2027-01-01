use core::ffi::c_void;
use std::sync::Arc;
use std::sync::Weak;

use wgpu_hal as hal;

use crate::deko3d::ffi;
use crate::deko3d::memory::destroy_block;
use crate::deko3d::shared::Shared;

#[derive(Debug)]
pub(crate) struct DummyTarget {
    pub(crate) image: Box<ffi::DkImage>,
    pub(crate) memory: ffi::DkMemBlock,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

#[derive(Debug)]
struct CallbackData {
    shared: Weak<Shared>,
    blocks: Vec<ffi::DkMemBlock>,
}

impl Drop for CallbackData {
    fn drop(&mut self) {
        for block in self.blocks.drain(..) {
            // SAFETY: Each block was allocated by add_memory into this CallbackData and is destroyed once here.
            unsafe { destroy_block(block) };
        }
    }
}

#[derive(Debug)]
pub(crate) struct Recording {
    pub(crate) cmd: ffi::DkCmdBuf,
    _callback_data: Box<CallbackData>,
    pub(crate) dummy_targets: Vec<DummyTarget>,
    pub(crate) list: ffi::DkCmdList,
    pub(crate) entries: u32,
    pub(crate) has_commands: bool,
    pub(crate) shared: Weak<Shared>,
}

// SAFETY: deko3d command buffers and command blocks belong to the device and are released after queue retirement.
unsafe impl Send for Recording {}
// SAFETY: Recording is immutable once shared with the queue and access is serialized by the queue mutex.
unsafe impl Sync for Recording {}

impl Recording {
    pub(crate) fn acquire(shared: Arc<Shared>) -> Result<Box<Self>, hal::DeviceError> {
        let recycled = shared.queue_lock.lock().retired.pop();
        let Some(recycled) = recycled else {
            return Self::new(shared);
        };
        match Arc::try_unwrap(recycled) {
            Ok(mut recording) => {
                // SAFETY: The queue fence that retired this Recording completed, so every list recorded into
                // its attached memory has finished executing and deko3d may recycle the command buffer.
                unsafe { ffi::dkCmdBufClear(recording.cmd) };
                recording.list = 0;
                recording.entries = 0;
                recording.has_commands = false;
                Ok(Box::new(recording))
            }
            Err(_) => Self::new(shared),
        }
    }

    pub(crate) fn new(shared: Arc<Shared>) -> Result<Box<Self>, hal::DeviceError> {
        let mut callback_data = Box::new(CallbackData {
            shared: Arc::downgrade(&shared),
            blocks: Vec::new(),
        });
        let user = core::ptr::from_mut::<CallbackData>(&mut callback_data).cast::<c_void>();
        let mut value = Box::new(Self {
            cmd: core::ptr::null_mut(),
            _callback_data: callback_data,
            dummy_targets: Vec::new(),
            list: 0,
            entries: 0,
            has_commands: false,
            shared: Arc::downgrade(&shared),
        });
        let mut maker = ffi::DkCmdBufMaker::defaults(shared.device);
        maker.userData = user;
        maker.cbAddMem = Some(add_memory);
        // SAFETY: userData targets the heap-stable Box<CallbackData> retained for the whole Recording lifetime.
        value.cmd = unsafe { ffi::dkCmdBufCreate(&maker) };
        if value.cmd.is_null() {
            return Err(hal::DeviceError::OutOfMemory);
        }
        Ok(value)
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        // SAFETY: cmd is destroyed before field drop frees CallbackData blocks and dummy image blocks.
        unsafe {
            ffi::dkCmdBufDestroy(self.cmd);
            for dummy in self.dummy_targets.drain(..) {
                destroy_block(dummy.memory);
            }
        }
    }
}

unsafe extern "C" fn add_memory(user: *mut c_void, cmd: ffi::DkCmdBuf, min_size: usize) {
    // SAFETY: userData points to the heap-stable CallbackData owned by the Recording issuing this
    // synchronous command-buffer request; no other reference to it is live during recording.
    let data = unsafe { &mut *user.cast::<CallbackData>() };
    let Some(shared) = data.shared.upgrade() else {
        command_oom()
    };
    let Ok(size) = u32::try_from(min_size) else {
        command_oom()
    };
    let size = size.next_multiple_of(ffi::DK_MEMBLOCK_ALIGNMENT).max(256 * 1024);
    // SAFETY: data holds a live device reference and requests deko3d command memory access flags.
    let Some(block) = (unsafe {
        crate::deko3d::mem_block_of(
            shared.device,
            size,
            ffi::DkMemBlockFlags_CpuUncached | ffi::DkMemBlockFlags_GpuCached,
            crate::deko3d::memory::BlockKind::Command,
        )
    }) else {
        command_oom()
    };
    data.blocks.push(block);
    // SAFETY: block is owned by data and covers at least min_size command bytes; cmd is the live handle
    // supplied by deko3d for this callback.
    unsafe { ffi::dkCmdBufAddMemory(cmd, block, 0, size) };
}

fn command_oom() -> ! {
    #[cfg(target_os = "horizon")]
    {
        crate::report_error("deko3d: command memory exhausted");
        crate::horizon::immediate_exit();
    }
    #[cfg(not(target_os = "horizon"))]
    std::process::abort();
}

#[derive(Debug)]
pub struct CommandBuffer {
    pub(crate) recording: Arc<Recording>,
}
