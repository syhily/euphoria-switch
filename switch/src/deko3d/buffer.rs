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

unsafe impl Send for Buffer {}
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
                    unsafe { shared.buffers.lock().take(shared.device, class) }.ok_or(hal::DeviceError::OutOfMemory)?;
                (Memory::Pooled { class, chunk }, chunk.gpu, chunk.cpu)
            }
            None => {
                let size = crate::deko3d::align_up(size, DK_MEMBLOCK_ALIGNMENT as u64);
                let size = u32::try_from(size).map_err(|_| hal::DeviceError::OutOfMemory)?;
                let block = unsafe { crate::deko3d::mem_block(shared.device, size, BUFFER_MEMORY) }
                    .ok_or(hal::DeviceError::OutOfMemory)?;
                let (gpu, cpu) = unsafe { (dkMemBlockGetGpuAddr(block), dkMemBlockGetCpuAddr(block).cast()) };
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
            Memory::Own(block) => unsafe { dkMemBlockDestroy(block) },
            Memory::Pooled { class, chunk } => self._shared.buffers.lock().give(class, chunk),
        }
    }

    pub(crate) fn ptr(&self, range: &hal::MemoryRange) -> *mut u8 {
        assert!(
            range.start <= range.end && range.end <= self.size,
            "range out of bounds"
        );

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

const SMALLEST: u32 = 8;
const CLASSES: usize = 13;
const POOL_BLOCK: u32 = 4 << 20;

unsafe impl Send for Pool {}

impl Pool {
    fn class(size: u64) -> Option<usize> {
        let bits = size.next_power_of_two().trailing_zeros().max(SMALLEST);
        let class = (bits - SMALLEST) as usize;
        (class < CLASSES).then_some(class)
    }

    unsafe fn take(&mut self, device: DkDevice, class: usize) -> Option<Chunk> {
        if self.free[class].is_empty() {
            let block = unsafe { crate::deko3d::mem_block(device, POOL_BLOCK, BUFFER_MEMORY) }?;
            self.blocks.push(block);
            let (gpu, cpu) = unsafe { (dkMemBlockGetGpuAddr(block), dkMemBlockGetCpuAddr(block).cast::<u8>()) };
            let size = 1u32 << (class as u32 + SMALLEST);
            for offset in (0..POOL_BLOCK).step_by(size as usize).rev() {
                self.free[class].push(Chunk {
                    gpu: gpu + offset as u64,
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
            unsafe { dkMemBlockDestroy(block) };
        }
    }
}
