use std::collections::BTreeMap;

use wgpu_hal as hal;

use crate::deko3d::ffi::DK_MEMBLOCK_ALIGNMENT;
use crate::deko3d::ffi::DkDevice;
use crate::deko3d::ffi::DkGpuAddr;
use crate::deko3d::ffi::DkMemBlock;
use crate::deko3d::ffi::DkMemBlockFlags_CpuUncached;
use crate::deko3d::ffi::DkMemBlockFlags_GpuCached;
use crate::deko3d::ffi::dkMemBlockDestroy;
use crate::deko3d::ffi::dkMemBlockGetCpuAddr;
use crate::deko3d::ffi::dkMemBlockGetGpuAddr;

#[derive(Debug)]
pub struct Buffer {
    pub(crate) memory: Memory,
    pub(crate) gpu: DkGpuAddr,
    pub(crate) cpu: *mut u8,
    pub(crate) size: u64,
    pub(crate) _shared: std::sync::Arc<crate::deko3d::Shared>,
}

#[derive(Debug)]
pub(crate) enum Memory {
    Own(DkMemBlock),
    Pooled { class: usize, chunk: Chunk },
}

// SAFETY: deko3d blocks have device lifetime and no thread affinity.
unsafe impl Send for Buffer {}
// SAFETY: wgpu-hal synchronizes CPU mappings with GPU access to the same range.
unsafe impl Sync for Buffer {}

impl Buffer {
    pub(crate) unsafe fn new(
        shared: &std::sync::Arc<crate::deko3d::Shared>,
        desc: &hal::BufferDescriptor,
    ) -> Result<Self, hal::DeviceError> {
        let size = desc.size.max(1);
        let (memory, gpu, cpu) = match Pool::class(size) {
            Some(class) => {
                let chunk = shared
                    .buffers
                    .lock()
                    .take(shared.device, class)
                    .ok_or(hal::DeviceError::OutOfMemory)?;
                (Memory::Pooled { class, chunk }, chunk.gpu, chunk.cpu)
            }
            None => {
                let size = crate::deko3d::align_up(size, DK_MEMBLOCK_ALIGNMENT as u64);
                let size = u32::try_from(size).map_err(|_| hal::DeviceError::OutOfMemory)?;
                // SAFETY: The requested size is block aligned and the device is live.
                let block = unsafe { crate::deko3d::mem_block(shared.device, size, BUFFER_MEMORY) }
                    .ok_or(hal::DeviceError::OutOfMemory)?;
                // SAFETY: Both queries refer to the newly allocated CPU-visible deko3d block.
                let (gpu, cpu) = unsafe { (dkMemBlockGetGpuAddr(block), dkMemBlockGetCpuAddr(block).cast::<u8>()) };
                if cpu.is_null() {
                    // SAFETY: The allocation has not yet been exposed to the HAL.
                    unsafe { dkMemBlockDestroy(block) };
                    return Err(hal::DeviceError::OutOfMemory);
                }
                (Memory::Own(block), gpu, cpu)
            }
        };
        Ok(Buffer {
            memory,
            gpu,
            cpu,
            size: desc.size,
            _shared: shared.clone(),
        })
    }

    pub(crate) unsafe fn free(self) {
        match self.memory {
            // SAFETY: The HAL retires the last use before returning ownership of this block.
            Memory::Own(block) => unsafe { dkMemBlockDestroy(block) },
            Memory::Pooled { class, chunk } => self._shared.buffers.lock().give(class, chunk),
        }
    }

    pub(crate) fn ptr(&self, range: &hal::MemoryRange) -> *mut u8 {
        assert!(
            range.start <= range.end && range.end <= self.size,
            "range out of bounds"
        );

        // SAFETY: The checked range lies in the live, non-null CPU mapping.
        unsafe { self.cpu.add(range.start as usize) }
    }
}

const BUFFER_MEMORY: u32 = DkMemBlockFlags_CpuUncached | DkMemBlockFlags_GpuCached;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Chunk {
    gpu: DkGpuAddr,
    cpu: *mut u8,
    slab: u64,
}

#[derive(Debug)]
struct Slab {
    block: DkMemBlock,
    size: usize,
    used: usize,
}

#[derive(Debug, Default)]
pub(crate) struct Pool {
    slabs: BTreeMap<u64, Slab>,
    free: [std::vec::Vec<Chunk>; CLASSES],
    next_slab: u64,
    idle_slab_bytes: usize,
}

const MIN_CHUNK_LOG2: u32 = 8;
const MAX_CHUNK_LOG2: u32 = 25;
const CLASSES: usize = 18;
const MIN_SLAB_BYTES: u64 = 64 * 1024;
const MAX_SLAB_BYTES: u64 = 4 * 1024 * 1024;
const SLAB_TARGET_CHUNKS: u64 = 4;
const POOL_IDLE_BUDGET: usize = 32 * 1024 * 1024;

const _: () = assert!(CLASSES as u32 == MAX_CHUNK_LOG2 - MIN_CHUNK_LOG2 + 1);

// SAFETY: The pool owns device-scoped slabs and is only accessed under its device mutex.
unsafe impl Send for Pool {}

impl Pool {
    fn class(size: u64) -> Option<usize> {
        let rounded = size.max(1).checked_next_power_of_two()?;
        let bits = rounded.trailing_zeros().max(MIN_CHUNK_LOG2);
        let class = (bits - MIN_CHUNK_LOG2) as usize;
        (class < CLASSES).then_some(class)
    }

    fn slab_size(class: usize) -> usize {
        let chunk = 1u64 << (class as u32 + MIN_CHUNK_LOG2);
        let want = (chunk * SLAB_TARGET_CHUNKS).clamp(MIN_SLAB_BYTES, MAX_SLAB_BYTES);
        ((want / chunk).max(1) * chunk) as usize
    }

    fn take(&mut self, device: DkDevice, class: usize) -> Option<Chunk> {
        while let Some(chunk) = self.free[class].pop() {
            if let Some(slab) = self.slabs.get_mut(&chunk.slab) {
                if slab.used == 0 {
                    self.idle_slab_bytes = self.idle_slab_bytes.saturating_sub(slab.size);
                }
                slab.used += 1;
                return Some(chunk);
            }
        }

        let size = Self::slab_size(class);
        // SAFETY: size is a positive multiple of DK_MEMBLOCK_ALIGNMENT and device is live.
        let block = unsafe { crate::deko3d::mem_block(device, size as u32, BUFFER_MEMORY) }?;
        // SAFETY: block is a live CpuUncached memblock and both queries return its mapping.
        let (gpu, cpu) = unsafe { (dkMemBlockGetGpuAddr(block), dkMemBlockGetCpuAddr(block).cast::<u8>()) };
        if cpu.is_null() {
            // SAFETY: No chunk of this slab was issued.
            unsafe { dkMemBlockDestroy(block) };
            return None;
        }
        let chunk_size = 1usize << (class as u32 + MIN_CHUNK_LOG2);
        let count = size / chunk_size;
        let slab_id = self.next_slab;
        self.next_slab = self.next_slab.wrapping_add(1);
        for index in (1..count).rev() {
            let offset = index * chunk_size;
            // SAFETY: offset is strictly below slab size and cpu maps size bytes.
            let chunk_cpu = unsafe { cpu.add(offset) };
            self.free[class].push(Chunk {
                gpu: gpu + offset as u64,
                cpu: chunk_cpu,
                slab: slab_id,
            });
        }
        self.slabs.insert(slab_id, Slab { block, size, used: 1 });
        Some(Chunk {
            gpu,
            cpu,
            slab: slab_id,
        })
    }

    fn give(&mut self, class: usize, chunk: Chunk) {
        let Some(slab) = self.slabs.get_mut(&chunk.slab) else {
            return;
        };
        let was_empty_after = slab.used == 1;
        slab.used = slab.used.saturating_sub(1);
        self.free[class].push(chunk);
        if was_empty_after && slab.used == 0 {
            self.idle_slab_bytes = self.idle_slab_bytes.saturating_add(slab.size);
            self.trim_idle();
        }
    }

    fn trim_idle(&mut self) {
        while self.idle_slab_bytes > POOL_IDLE_BUDGET {
            let victim = self.slabs.iter().find(|(_, slab)| slab.used == 0).map(|(&id, _)| id);
            let Some(id) = victim else {
                break;
            };
            if let Some(slab) = self.slabs.remove(&id) {
                self.idle_slab_bytes = self.idle_slab_bytes.saturating_sub(slab.size);
                // SAFETY: slab.used == 0 means all its chunks were returned after GPU completion.
                unsafe { dkMemBlockDestroy(slab.block) };
            }
        }
    }

    pub(crate) unsafe fn destroy(&mut self) {
        for (_, slab) in std::mem::take(&mut self.slabs) {
            // SAFETY: The queue is idle and all pooled suballocations have been retired.
            unsafe { dkMemBlockDestroy(slab.block) };
        }
        for list in &mut self.free {
            list.clear();
        }
        self.idle_slab_bytes = 0;
    }
}
