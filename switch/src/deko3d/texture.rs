use std::boxed::Box;
use std::sync::Arc;

use wgpu_types as wgt;

use crate::deko3d::ffi::DK_MEMBLOCK_ALIGNMENT;
use crate::deko3d::ffi::DkImage;
use crate::deko3d::ffi::DkImageView;
use crate::deko3d::ffi::DkMemBlock;
use crate::deko3d::ffi::DkMemBlockFlags_GpuCached;
use crate::deko3d::ffi::DkMemBlockFlags_Image;
use crate::deko3d::ffi::dkMemBlockDestroy;
use crate::deko3d::mem_block;
use crate::deko3d::shared::Shared;

const SLAB_BYTES: u32 = 64 * DK_MEMBLOCK_ALIGNMENT;
const IMAGE_FLAGS: u32 = DkMemBlockFlags_GpuCached | DkMemBlockFlags_Image;

#[derive(Debug)]
pub(crate) struct ImageMemory {
    pub(crate) block: DkMemBlock,
    pub(crate) offset: u32,
    pages: u64,
}

#[derive(Debug)]
struct Slab {
    block: DkMemBlock,
    occupied: u64,
}

#[derive(Debug, Default)]
pub(crate) struct ImagePool(Vec<Slab>);

impl ImagePool {
    pub(crate) fn allocate(shared: &Shared, size: u32, alignment: u64) -> Option<ImageMemory> {
        if size == 0 {
            return None;
        }
        if size > SLAB_BYTES / 2 || alignment > u64::from(DK_MEMBLOCK_ALIGNMENT) {
            // SAFETY: The device is live and size is rounded to the layout and block alignments.
            let block = unsafe { mem_block(shared.device, size, IMAGE_FLAGS) }?;
            return Some(ImageMemory {
                block,
                offset: 0,
                pages: 0,
            });
        }
        let count = size / DK_MEMBLOCK_ALIGNMENT;
        let mask = (1u64 << count) - 1;
        let mut pool = shared.image_pool.lock();
        for slab in &mut pool.0 {
            let mut free = !slab.occupied;
            while free != 0 {
                let start = free.trailing_zeros();
                if start + count > 64 {
                    break;
                }
                let pages = mask << start;
                if slab.occupied & pages == 0 {
                    slab.occupied |= pages;
                    return Some(ImageMemory {
                        block: slab.block,
                        offset: start * DK_MEMBLOCK_ALIGNMENT,
                        pages,
                    });
                }
                free &= free - 1;
            }
        }
        // SAFETY: The retained device owns the page-aligned image block.
        let block = unsafe { mem_block(shared.device, SLAB_BYTES, IMAGE_FLAGS) }?;
        pool.0.push(Slab { block, occupied: mask });
        Some(ImageMemory {
            block,
            offset: 0,
            pages: mask,
        })
    }

    pub(crate) fn release(shared: &Shared, memory: ImageMemory) {
        if memory.pages != 0 {
            let mut pool = shared.image_pool.lock();
            let index = pool
                .0
                .iter()
                .position(|slab| slab.block == memory.block)
                .expect("live image slab");
            let slab = &mut pool.0[index];
            slab.occupied &= !memory.pages;
            if slab.occupied != 0 {
                return;
            }
            pool.0.swap_remove(index);
        }
        // SAFETY: wgpu-hal retires all uses before destroy_texture and the last allocation owns the block.
        unsafe { dkMemBlockDestroy(memory.block) };
    }
}

#[derive(Debug)]
pub struct Texture {
    pub(crate) image: Box<DkImage>,
    pub(crate) mem_block: Option<ImageMemory>,
    pub(crate) _shared: Option<Arc<Shared>>,
    pub(crate) format: wgt::TextureFormat,
    pub(crate) samples: u32,
    pub(crate) is_3d: bool,
    pub(crate) layers: u32,
    pub(crate) slot: Option<i32>,
}

impl Texture {
    pub(crate) fn is_3d(&self) -> bool {
        self.is_3d
    }
}

// SAFETY: deko3d image handles are device-scoped and wgpu-hal retains their backing block.
unsafe impl Send for Texture {}
// SAFETY: Initialized image metadata is immutable and GPU access is ordered by the queue.
unsafe impl Sync for Texture {}

#[derive(Debug)]
pub struct TextureView {
    pub(crate) view: DkImageView,
    pub(crate) descriptor: Option<u32>,
    pub(crate) storage_descriptor: Option<u32>,
    pub(crate) format: wgt::TextureFormat,
}

// SAFETY: wgpu-hal keeps the source image alive until its last view is destroyed.
unsafe impl Send for TextureView {}
// SAFETY: A deko3d image view refers to immutable image metadata for the lifetime of the view.
unsafe impl Sync for TextureView {}
