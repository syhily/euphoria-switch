use core::ffi::c_void;
use std::sync::Arc;
use std::sync::Weak;

use wgpu_hal as hal;

use crate::deko3d::ffi;
use crate::deko3d::shared::Shared;

#[derive(Debug)]
pub(crate) struct DummyTarget {
    pub(crate) image: Box<ffi::DkImage>,
    pub(crate) memory: ffi::DkMemBlock,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

#[derive(Debug)]
pub(crate) struct Recording {
    pub(crate) cmd: ffi::DkCmdBuf,
    pub(crate) blocks: Vec<ffi::DkMemBlock>,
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
    pub(crate) fn new(shared: Arc<Shared>) -> Result<Box<Self>, hal::DeviceError> {
        let mut value = Box::new(Self {
            cmd: core::ptr::null_mut(),
            blocks: Vec::new(),
            dummy_targets: Vec::new(),
            list: 0,
            entries: 0,
            has_commands: false,
            shared: Arc::downgrade(&shared),
        });
        let mut maker = ffi::DkCmdBufMaker::defaults(shared.device);
        maker.userData = core::ptr::from_mut::<Self>(&mut value).cast::<c_void>();
        maker.cbAddMem = Some(add_memory);
        // SAFETY: value remains at its current Box address until drop calls dkCmdBufDestroy.
        value.cmd = unsafe { ffi::dkCmdBufCreate(&maker) };
        if value.cmd.is_null() {
            return Err(hal::DeviceError::OutOfMemory);
        }
        Ok(value)
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        // SAFETY: Recording owns this command buffer and backing memory blocks and is no longer referenced by the
        // queue.
        unsafe {
            ffi::dkCmdBufDestroy(self.cmd);
            for block in self.blocks.drain(..) {
                ffi::dkMemBlockDestroy(block);
            }
            for dummy in self.dummy_targets.drain(..) {
                ffi::dkMemBlockDestroy(dummy.memory);
            }
        }
    }
}

unsafe extern "C" fn add_memory(user: *mut c_void, cmd: ffi::DkCmdBuf, min_size: usize) {
    // SAFETY: userData is the Box<Recording> allocation retained by its owner until Recording::drop.
    let recording = unsafe { &mut *user.cast::<Recording>() };
    let Some(shared) = recording.shared.upgrade() else {
        command_oom()
    };
    let Ok(size) = u32::try_from(min_size) else {
        command_oom()
    };
    let size = size.next_multiple_of(ffi::DK_MEMBLOCK_ALIGNMENT).max(256 * 1024);
    // SAFETY: recording holds a live device and requests deko3d command memory access flags.
    let Some(block) = (unsafe {
        crate::deko3d::mem_block(
            shared.device,
            size,
            ffi::DkMemBlockFlags_CpuUncached | ffi::DkMemBlockFlags_GpuCached,
        )
    }) else {
        command_oom()
    };
    recording.blocks.push(block);
    // SAFETY: block is owned by recording and covers at least min_size command bytes.
    // SAFETY: cmd is the live handle supplied by deko3d for this callback; block covers at least min_size bytes.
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
