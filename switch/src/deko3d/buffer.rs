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
                let chunk =
                    // SAFETY: The device is retained and the pool lock grants exclusive access to this allocation class.
                    unsafe { shared.buffers.lock().take(shared.device, class) }.ok_or(hal::DeviceError::OutOfMemory)?;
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
}

#[derive(Debug, Default)]
pub(crate) struct Pool {
    blocks: std::vec::Vec<DkMemBlock>,
    free: [std::vec::Vec<Chunk>; CLASSES],
}

const MIN_CHUNK_LOG2: u32 = 8;
const CLASSES: usize = 13;
const POOL_BLOCK: u32 = 4 << 20;

// SAFETY: The pool owns device-scoped allocations and is only accessed under its device mutex.
unsafe impl Send for Pool {}

impl Pool {
    fn class(size: u64) -> Option<usize> {
        let bits = size.next_power_of_two().trailing_zeros().max(MIN_CHUNK_LOG2);
        let class = (bits - MIN_CHUNK_LOG2) as usize;
        (class < CLASSES).then_some(class)
    }

    unsafe fn take(&mut self, device: DkDevice, class: usize) -> Option<Chunk> {
        if self.free[class].is_empty() {
            // SAFETY: The pooled block is page aligned and uses uncached CPU access.
            let block = unsafe { crate::deko3d::mem_block(device, POOL_BLOCK, BUFFER_MEMORY) }?;
            // SAFETY: The new uncached block is owned by this pool.
            let (gpu, cpu) = unsafe { (dkMemBlockGetGpuAddr(block), dkMemBlockGetCpuAddr(block).cast::<u8>()) };
            if cpu.is_null() {
                // SAFETY: No suballocation from this block has been issued.
                unsafe { dkMemBlockDestroy(block) };
                return None;
            }
            self.blocks.push(block);
            let size = 1u32 << (class as u32 + MIN_CHUNK_LOG2);
            for offset in (0..POOL_BLOCK).step_by(size as usize).rev() {
                self.free[class].push(Chunk {
                    gpu: gpu + offset as u64,
                    // SAFETY: The block is CPU mapped and offset is strictly below its allocation size.
                    cpu: unsafe { cpu.add(offset as usize) },
                });
            }
        }
        self.free[class].pop()
    }

    fn give(&mut self, class: usize, chunk: Chunk) {
        self.free[class].push(chunk);
    }

    pub(crate) unsafe fn destroy(&mut self) {
        for block in self.blocks.drain(..) {
            // SAFETY: The queue is idle and all pooled suballocations have been retired.
            unsafe { dkMemBlockDestroy(block) };
        }
    }
}
