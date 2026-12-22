use core::ptr;
use std::boxed::Box;
use std::vec::Vec;

use parking_lot::Mutex;
use wgpu_hal as hal;

use crate::deko3d::CODE_MEMORY_SIZE;
use crate::deko3d::align_up;
use crate::deko3d::buffer;
use crate::deko3d::ffi::DK_SHADER_CODE_ALIGNMENT;
use crate::deko3d::ffi::DK_SHADER_CODE_UNUSABLE_SIZE;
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
use crate::deko3d::inline::dkShaderMakerDefaults;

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
        let word = |i: usize| -> Option<u32> { Some(u32::from_le_bytes(dksh.get(i * 4..i * 4 + 4)?.try_into().ok()?)) };
        let [magic, _, control, code, _, programs] = [word(0)?, word(1)?, word(2)?, word(3)?, word(4)?, word(5)?];
        if magic != 0x4853_4b44 || programs != 1 || control as usize + code as usize > dksh.len() {
            log::error!("deko3d: not a one-program DKSH ({} bytes)", dksh.len());
            return None;
        }
        let offset = align_up(self.used as u64, DK_SHADER_CODE_ALIGNMENT as u64) as u32;
        if offset as u64 + code as u64 > (CODE_MEMORY_SIZE - DK_SHADER_CODE_UNUSABLE_SIZE) as u64 {
            log::error!(
                "deko3d: shader code memory full ({} bytes needed, {} used)",
                code,
                self.used
            );
            return None;
        }
        unsafe {
            let dst = dkMemBlockGetCpuAddr(self.mem_block).cast::<u8>().add(offset as usize);
            ptr::copy_nonoverlapping(dksh.as_ptr().add(control as usize), dst, code as usize);
        }
        let mut maker = unsafe { core::mem::zeroed::<DkShaderMaker>() };
        unsafe { dkShaderMakerDefaults(&mut maker, self.mem_block, offset) };
        maker.control = dksh.as_ptr().cast();
        maker.programId = 0;
        let mut shader = unsafe { core::mem::zeroed::<DkShader>() };
        unsafe { dkShaderInitialize(&mut shader, &maker) };
        let shader = std::sync::Arc::new(shader);
        self.used = offset + code;
        self.loaded.insert(key.to_string(), std::sync::Arc::clone(&shader));
        Some(shader)
    }
}

#[derive(Debug)]
pub(crate) struct Descriptors {
    pub(crate) images: DkMemBlock,
    pub(crate) samplers: DkMemBlock,
    pub(crate) free_images: Vec<u32>,
    pub(crate) free_samplers: Vec<u32>,
}

impl Descriptors {
    pub(crate) fn new_image(&mut self, view: &DkImageView, load_store: bool) -> Option<u32> {
        let i = self.free_images.pop()?;
        unsafe {
            let d = dkMemBlockGetCpuAddr(self.images)
                .cast::<DkImageDescriptor>()
                .add(i as usize);
            dkImageDescriptorInitialize(d, view, load_store, false);
        }
        Some(i)
    }
    pub(crate) fn new_sampler(&mut self, m: &DkSampler) -> Option<u32> {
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
    pub(crate) in_flight: u32,
    pub(crate) unfenced: u32,
    pub(crate) fenced: std::collections::VecDeque<(Box<DkFence>, u32)>,
}

unsafe impl Send for QueueState {}

impl QueueState {
    pub(crate) fn add(&mut self, entries: u32) {
        self.in_flight += entries;
        self.unfenced += entries;
    }

    pub(crate) fn fenced(&mut self, fence: Box<DkFence>) {
        self.fenced.push_back((fence, core::mem::take(&mut self.unfenced)));
    }

    pub(crate) fn reclaim(&mut self) {
        while let Some((fence, entries)) = self.fenced.front_mut() {
            if unsafe { dkFenceWait(&mut **fence, 0) } != DkResult::DkResult_Success {
                break;
            }
            self.in_flight = self.in_flight.saturating_sub(*entries);
            self.fenced.pop_front();
        }
    }

    pub(crate) fn idle(&mut self) {
        self.in_flight = 0;
        self.unfenced = 0;
        self.fenced.clear();
    }
}

pub(crate) const RING_BUDGET: u32 = 1536;
pub(crate) const FLUSH_ENTRIES: u32 = 4;

#[derive(Debug, Default)]
pub(crate) struct Pending {
    pub(crate) completed: hal::FenceValue,
    pub(crate) in_flight: Vec<(hal::FenceValue, Box<DkFence>)>,
}
