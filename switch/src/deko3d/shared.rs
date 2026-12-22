use core::ptr;
use std::boxed::Box;
use std::vec::Vec;

use parking_lot::Mutex;
use wgpu_hal as hal;

use crate::deko3d::buffer;
use crate::deko3d::dksh::aligned_code_offset;
use crate::deko3d::dksh::code_fits_in_budget;
use crate::deko3d::dksh::parse_dksh;
use crate::deko3d::ffi::DkDevice;
use crate::deko3d::ffi::DkFence;
use crate::deko3d::ffi::DkImageDescriptor;
use crate::deko3d::ffi::DkImageView;
use crate::deko3d::ffi::DkMemBlock;
use crate::deko3d::ffi::DkQueue;
use crate::deko3d::ffi::DkResult;
use crate::deko3d::ffi::DkSampler;
use crate::deko3d::ffi::DkSamplerDescriptor;
use crate::deko3d::ffi::DkShader;
use crate::deko3d::ffi::DkShaderMaker;
use crate::deko3d::ffi::dkDeviceDestroy;
use crate::deko3d::ffi::dkFenceWait;
use crate::deko3d::ffi::dkImageDescriptorInitialize;
use crate::deko3d::ffi::dkMemBlockDestroy;
use crate::deko3d::ffi::dkMemBlockGetCpuAddr;
use crate::deko3d::ffi::dkQueueDestroy;
use crate::deko3d::ffi::dkQueueWaitIdle;
use crate::deko3d::ffi::dkSamplerDescriptorInitialize;
use crate::deko3d::ffi::dkShaderInitialize;
use crate::deko3d::slots::SlotPool;

#[derive(Debug)]
pub(crate) struct CodeMemory {
    pub(crate) mem_block: DkMemBlock,
    pub(crate) used: u32,
    pub(crate) loaded: std::collections::HashMap<String, std::sync::Arc<DkShader>>,
}

impl CodeMemory {
    pub(crate) fn load(&mut self, key: &str, dksh: &[u8]) -> Option<std::sync::Arc<DkShader>> {
        if let Some(cached) = self.loaded.get(key) {
            return Some(std::sync::Arc::clone(cached));
        }
        let layout = match parse_dksh(dksh) {
            Ok(layout) => layout,
            Err(error) => {
                log::error!("deko3d: invalid DKSH ({} bytes): {error}", dksh.len());
                return None;
            }
        };
        let offset = aligned_code_offset(self.used);
        if !code_fits_in_budget(self.used, layout.code_size) {
            log::error!(
                "deko3d: shader code memory full ({} bytes needed, {} used)",
                layout.code_size,
                self.used
            );
            return None;
        }
        unsafe {
            let dst = dkMemBlockGetCpuAddr(self.mem_block).cast::<u8>().add(offset as usize);
            ptr::copy_nonoverlapping(
                dksh.as_ptr().add(layout.code_offset as usize),
                dst,
                layout.code_size as usize,
            );
        }
        let mut maker = DkShaderMaker::defaults(self.mem_block, offset);
        maker.control = dksh.as_ptr().cast();
        maker.programId = 0;
        let mut shader = DkShader::default();
        unsafe { dkShaderInitialize(&mut shader, &maker) };
        let shader = std::sync::Arc::new(shader);
        self.used = offset + layout.code_size;
        self.loaded.insert(key.to_string(), std::sync::Arc::clone(&shader));
        Some(shader)
    }
}

#[derive(Debug)]
pub(crate) struct Descriptors {
    pub(crate) images: DkMemBlock,
    pub(crate) samplers: DkMemBlock,
    pub(crate) free_images: SlotPool,
    pub(crate) free_samplers: SlotPool,
}

impl Descriptors {
    pub(crate) fn new_image(&mut self, view: &DkImageView, load_store: bool) -> Option<u32> {
        let i = self.free_images.allocate()?;
        unsafe {
            let d = dkMemBlockGetCpuAddr(self.images)
                .cast::<DkImageDescriptor>()
                .add(i as usize);
            dkImageDescriptorInitialize(d, view, load_store, false);
        }
        Some(i)
    }
    pub(crate) fn new_sampler(&mut self, m: &DkSampler) -> Option<u32> {
        let i = self.free_samplers.allocate()?;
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
    pub(crate) queue: DkQueue,
    pub(crate) queue_lock: Mutex<QueueState>,
    pub(crate) zeros: DkMemBlock,
    pub(crate) code: Mutex<CodeMemory>,
    pub(crate) descriptors: Mutex<Descriptors>,
    pub(crate) ubo: DkMemBlock,
    pub(crate) placeholder_mem: DkMemBlock,
    pub(crate) buffers: Mutex<buffer::Pool>,
}

unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

impl Shared {
    pub(crate) fn lock_queue(&self) -> parking_lot::MutexGuard<'_, QueueState> {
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
            dkMemBlockDestroy(self.placeholder_mem);
            dkDeviceDestroy(self.device);
        }
        log::warn!("deko3d: device destroyed");
    }
}

#[derive(Debug, Default)]
pub(crate) struct QueueState {
    pub(crate) ledger: crate::deko3d::ring::RingLedger,
    fence_handles: std::collections::VecDeque<Box<DkFence>>,
}

unsafe impl Send for QueueState {}

impl QueueState {
    pub(crate) fn add(&mut self, entries: u32) {
        self.ledger.add(entries);
    }

    pub(crate) fn fenced(&mut self, fence: Box<DkFence>) {
        self.ledger.fenced();
        self.fence_handles.push_back(fence);
    }

    pub(crate) fn exceeds_budget(&self, incoming_entries: u32, reserve_flush: u32, budget: u32) -> bool {
        self.ledger.exceeds_budget(incoming_entries, reserve_flush, budget)
    }

    pub(crate) fn reclaim(&mut self) {
        while let Some(front) = self.fence_handles.front_mut() {
            // SAFETY: front is a live heap-allocated DkFence polled with zero timeout and handle order matches ledger
            // order.
            let done = unsafe { dkFenceWait(front.as_mut(), 0) } == DkResult::DkResult_Success;
            if !done {
                break;
            }
            self.fence_handles.pop_front();
            self.ledger.pop_front();
        }
    }

    pub(crate) fn idle(&mut self) {
        self.ledger.clear();
        self.fence_handles.clear();
    }
}

#[derive(Debug, Default)]
pub(crate) struct Pending {
    pub(crate) completed: hal::FenceValue,
    pub(crate) in_flight: Vec<(hal::FenceValue, Box<DkFence>)>,
}
