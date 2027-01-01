use core::ptr;
use std::boxed::Box;
use std::collections::VecDeque;
use std::sync::Arc;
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
use crate::deko3d::ffi::dkMemBlockGetCpuAddr;
use crate::deko3d::ffi::dkQueueDestroy;
use crate::deko3d::ffi::dkQueueWaitIdle;
use crate::deko3d::ffi::dkSamplerDescriptorInitialize;
use crate::deko3d::ffi::dkShaderInitialize;
use crate::deko3d::ffi::dkShaderIsValid;
use crate::deko3d::memory::DescriptorKind;
use crate::deko3d::memory::destroy_block;
use crate::deko3d::memory::note_descriptor;
use crate::deko3d::recording::Recording;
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
    ) -> Result<crate::deko3d::pipeline::CompiledStage, String> {
        let layout = parse_dksh(dksh).map_err(|error| {
            log::error!("deko3d: invalid DKSH ({} bytes): {error}", dksh.len());
            format!("invalid DKSH {key}: {error}")
        })?;
        let expected = match stage {
            naga::ShaderStage::Vertex => 0u32,
            naga::ShaderStage::Fragment => 1,
            naga::ShaderStage::Compute => 5,
            _ => return Err(format!("unsupported DKSH stage {stage:?}")),
        };
        let base = layout.program_header_offset();
        if dksh[base..base + 4] != expected.to_le_bytes() {
            return Err(format!("DKSH stage mismatch: {key} expected {stage:?}"));
        }
        let cost = crate::deko3d::dksh::program_cost(&layout, dksh)
            .map_err(|error| format!("missing program cost for {key}: {error}"))?;
        if cost.per_warp_scratch_bytes > self.queue_scratch_per_warp || !(1..=255).contains(&cost.num_gprs) {
            return Err(format!("DKSH {key} exceeds queue budget: {cost:?}"));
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
        // SAFETY: The DKSH section is bounds-checked and the aligned destination fits the CPU-visible code block.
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
        // SAFETY: deko3d copies the program header from the live control section and references device-owned code.
        unsafe {
            dkShaderInitialize(&mut shader, &maker);
        }
        // SAFETY: The initialized shader storage is still live.
        if !unsafe { dkShaderIsValid(&shader) } {
            let message = format!("dkShaderInitialize produced an invalid shader for {key}");
            log::error!("deko3d: {message}");
            return Err(message);
        }
        let shader = std::sync::Arc::new(shader);
        self.used = offset + layout.code_size;
        self.loaded
            .insert(key.to_string(), (std::sync::Arc::clone(&shader), cost));
        Ok(crate::deko3d::pipeline::CompiledStage { shader, cost })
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
        note_descriptor(DescriptorKind::Image, 1);
        // SAFETY: The allocated slot is exclusive and within the mapped image descriptor block.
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
        note_descriptor(DescriptorKind::Sampler, 1);
        // SAFETY: The allocated slot is exclusive and within the mapped sampler descriptor block.
        unsafe {
            let d = (base as *mut DkSamplerDescriptor).add(i as usize);
            dkSamplerDescriptorInitialize(d, m);
        }
        Some(i)
    }
}

#[derive(Debug)]
pub(crate) struct Shared {
    pub(crate) shaders: crate::deko3d::store::ShaderStore,
    pub(crate) device: DkDevice,
    pub(crate) queue: DkQueue,
    pub(crate) queue_lock: Mutex<QueueState>,
    pub(crate) zeros: DkMemBlock,
    pub(crate) code: Mutex<CodeMemory>,
    pub(crate) descriptors: Mutex<Descriptors>,
    pub(crate) ubo: DkMemBlock,
    pub(crate) placeholder_mem: DkMemBlock,
    pub(crate) buffers: Mutex<buffer::Pool>,
    pub(crate) image_pool: Mutex<crate::deko3d::texture::ImagePool>,
}

// SAFETY: deko3d handles are device-scoped; the last shared owner drains the queue before destroying them.
unsafe impl Send for Shared {}
// SAFETY: Queue, code, buffer and image pools, and descriptors are serialized by their respective locks.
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
        // SAFETY: The final device owner retains all backing blocks until the queue is idle.
        // SAFETY: Queue belongs to the live device; waiting makes all submissions retire before handles drop.
        unsafe { dkQueueWaitIdle(self.queue) };
        let queue_state = self.queue_lock.get_mut();
        queue_state.idle();
        queue_state.retired.clear();
        // SAFETY: Queue is idle and all retained command buffers have been destroyed.
        unsafe {
            dkQueueDestroy(self.queue);
            self.buffers.get_mut().destroy();
            destroy_block(self.zeros);
            destroy_block(self.code.get_mut().mem_block);
            let d = self.descriptors.get_mut();
            destroy_block(d.images);
            destroy_block(d.samplers);
            destroy_block(self.ubo);
            destroy_block(self.placeholder_mem);
            dkDeviceDestroy(self.device);
        }
        log::warn!("deko3d: device destroyed");
    }
}

#[derive(Debug, Default)]
pub(crate) struct QueueState {
    pub(crate) ledger: crate::deko3d::ring::RingLedger,
    fence_handles: std::collections::VecDeque<(Box<DkFence>, Vec<Arc<Recording>>)>,
    pub(crate) retired: Vec<Arc<Recording>>,
}

impl QueueState {
    pub(crate) fn add(&mut self, entries: u32) {
        self.ledger.add(entries);
    }

    pub(crate) fn fenced(&mut self, fence: Box<DkFence>) {
        self.ledger.fenced();
        self.fence_handles.push_back((fence, Vec::new()));
    }

    pub(crate) fn retain_recording(&mut self, recordings: Vec<Arc<Recording>>) {
        if let Some(last) = self.fence_handles.back_mut() {
            last.1.extend(recordings);
        }
    }

    fn retire(&mut self, recordings: Vec<Arc<Recording>>) {
        let room = RETIRED_RECORDINGS.saturating_sub(self.retired.len());
        self.retired.extend(recordings.into_iter().take(room));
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
        while let Some((front, _)) = self.fence_handles.front_mut() {
            let wait_ns = if first { timeout_ns } else { 0 };
            first = false;
            // SAFETY: front is a live heap-allocated DkFence polled and handle order matches ledger order.
            let done = unsafe { dkFenceWait(front.as_mut(), wait_ns) } == DkResult::DkResult_Success;
            if !done {
                break;
            }
            let (_, recordings) = self.fence_handles.pop_front().expect("front checked above");
            self.retire(recordings);
            reclaimed = reclaimed.saturating_add(self.ledger.pop_front().unwrap_or(0));
        }
        reclaimed
    }

    pub(crate) fn idle(&mut self) {
        self.ledger.clear();
        let recordings: Vec<Arc<Recording>> = self
            .fence_handles
            .drain(..)
            .flat_map(|(_, recordings)| recordings)
            .collect();
        self.retire(recordings);
    }
}

const RETIRED_RECORDINGS: usize = 6;

#[derive(Debug, Default)]
pub(crate) struct Pending {
    pub(crate) completed: hal::FenceValue,
    pub(crate) in_flight: VecDeque<(hal::FenceValue, Box<DkFence>)>,
}
