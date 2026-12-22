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
use crate::deko3d::ffi::dkShaderIsValid;
use crate::deko3d::slots::SlotPool;

#[derive(Debug)]
pub(crate) struct CodeMemory {
    pub(crate) mem_block: DkMemBlock,
    pub(crate) used: u32,
    pub(crate) queue_scratch_per_warp: u32,
    pub(crate) loaded: std::collections::HashMap<String, (std::sync::Arc<DkShader>, crate::deko3d::dksh::DkshCost)>,
}

impl CodeMemory {
    pub(crate) fn get(&self, key: &str) -> Option<(std::sync::Arc<DkShader>, crate::deko3d::dksh::DkshCost)> {
        self.loaded.get(key).cloned()
    }

    pub(crate) fn load(
        &mut self,
        key: &str,
        dksh: &[u8],
        stage: naga::ShaderStage,
    ) -> Result<std::sync::Arc<DkShader>, String> {
        if let Some((cached, _)) = self.loaded.get(key) {
            return Ok(std::sync::Arc::clone(cached));
        }
        let layout = parse_dksh(dksh).map_err(|error| {
            log::error!("deko3d: invalid DKSH ({} bytes): {error}", dksh.len());
            format!("invalid DKSH {key}: {error}")
        })?;
        if stage == naga::ShaderStage::Compute {
            let scratch = crate::deko3d::dksh::program_cost(&layout, dksh)
                .map_err(|error| format!("missing compute program cost for {key}: {error}"))?
                .per_warp_scratch_bytes;
            if !crate::deko3d::budget::scratch_within_budget(scratch, self.queue_scratch_per_warp) {
                let message = format!(
                    "compute shader {key} requires {scratch} bytes scratch per warp, queue budget is {}",
                    self.queue_scratch_per_warp
                );
                log::error!("deko3d: {message}");
                return Err(message);
            }
        }
        let offset = aligned_code_offset(self.used);
        if !code_fits_in_budget(self.used, layout.code_size) {
            let message = format!(
                "shader code memory full ({} bytes needed, {} used)",
                layout.code_size, self.used
            );
            log::error!("deko3d: {message}");
            return Err(message);
        }
        unsafe {
            let base = core::ptr::NonNull::new(dkMemBlockGetCpuAddr(self.mem_block)).ok_or_else(|| {
                log::error!("deko3d: code memory block has no CPU address");
                "code memory block has no CPU address".to_string()
            })?;
            ptr::copy_nonoverlapping(
                dksh.as_ptr().add(layout.code_offset as usize),
                base.as_ptr().cast::<u8>().add(offset as usize),
                layout.code_size as usize,
            );
        }
        let mut maker = DkShaderMaker::defaults(self.mem_block, offset);
        maker.control = dksh.as_ptr().cast();
        maker.programId = 0;
        let mut shader = DkShader::default();
        unsafe {
            dkShaderInitialize(&mut shader, &maker);
        }
        if !unsafe { dkShaderIsValid(&shader) } {
            let message = format!("dkShaderInitialize produced an invalid shader for {key}");
            log::error!("deko3d: {message}");
            return Err(message);
        }
        let cost = crate::deko3d::dksh::program_cost(&layout, dksh)
            .map_err(|error| format!("missing program cost for {key}: {error}"))?;
        let shader = std::sync::Arc::new(shader);
        self.used = offset + layout.code_size;
        self.loaded
            .insert(key.to_string(), (std::sync::Arc::clone(&shader), cost));
        Ok(shader)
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
        // SAFETY: self.images is an initialized descriptor MemBlock owned by Descriptors.
        let base = unsafe { dkMemBlockGetCpuAddr(self.images) };
        if base.is_null() {
            self.free_images.release(i);
            return None;
        }
        unsafe {
            let d = (base as *mut DkImageDescriptor).add(i as usize);
            dkImageDescriptorInitialize(d, view, load_store, false);
        }
        Some(i)
    }
    pub(crate) fn new_sampler(&mut self, m: &DkSampler) -> Option<u32> {
        let i = self.free_samplers.allocate()?;
        // SAFETY: self.samplers is an initialized descriptor MemBlock owned by Descriptors.
        let base = unsafe { dkMemBlockGetCpuAddr(self.samplers) };
        if base.is_null() {
            self.free_samplers.release(i);
            return None;
        }
        unsafe {
            let d = (base as *mut DkSamplerDescriptor).add(i as usize);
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

    pub(crate) fn reclaim(&mut self) -> u32 {
        self.reclaim_blocking(0)
    }

    pub(crate) fn reclaim_blocking(&mut self, timeout_ns: i64) -> u32 {
        let mut reclaimed = 0u32;
        let mut first = true;
        while let Some(front) = self.fence_handles.front_mut() {
            let wait_ns = if first { timeout_ns } else { 0 };
            first = false;
            // SAFETY: front is a live heap-allocated DkFence polled and handle order matches ledger order.
            let done = unsafe { dkFenceWait(front.as_mut(), wait_ns) } == DkResult::DkResult_Success;
            if !done {
                break;
            }
            self.fence_handles.pop_front();
            reclaimed = reclaimed.saturating_add(self.ledger.pop_front().unwrap_or(0));
        }
        reclaimed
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
