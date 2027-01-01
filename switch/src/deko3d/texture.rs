use std::boxed::Box;
use std::sync::Arc;

use wgpu_types as wgt;

use crate::deko3d::ffi::DK_MEMBLOCK_ALIGNMENT;
use crate::deko3d::ffi::DkImage;
use crate::deko3d::ffi::DkImageView;
use crate::deko3d::ffi::DkMemBlock;
use crate::deko3d::ffi::DkMemBlockFlags_GpuCached;
use crate::deko3d::ffi::DkMemBlockFlags_Image;
use crate::deko3d::mem_block;
use crate::deko3d::memory::destroy_block;
use crate::deko3d::shared::Shared;

const PAGE_BYTES: u32 = DK_MEMBLOCK_ALIGNMENT;

#[derive(Clone, Copy, Debug)]
struct SlabTier {
    slab_pages: u32,

    max_pages: u32,
}

const SMALL_TIER: SlabTier = SlabTier {
    slab_pages: 64,
    max_pages: 32,
};

const DIALOGUE_TIER: SlabTier = SlabTier {
    slab_pages: 512,
    max_pages: 256,
};

const IMAGE_FLAGS: u32 = DkMemBlockFlags_GpuCached | DkMemBlockFlags_Image;

#[derive(Debug)]
pub(crate) struct ImageMemory {
    pub(crate) block: DkMemBlock,
    pub(crate) offset: u32,
    pages: u32,
}

#[derive(Debug)]
struct Slab {
    block: DkMemBlock,
    tier: SlabTier,
    occupied: Vec<bool>,
}

#[derive(Debug, Default)]
pub(crate) struct ImagePool(Vec<Slab>);

impl ImagePool {
    fn place(occupied: &mut [bool], pages: u32) -> Option<u32> {
        let mut run = 0u32;
        for (page, used) in occupied.iter_mut().enumerate() {
            if *used {
                run = 0;
                continue;
            }
            run += 1;
            if run == pages {
                let first = page + 1 - pages as usize;
                occupied[first..=page].fill(true);
                return Some(first as u32);
            }
        }
        None
    }

    pub(crate) fn allocate(shared: &Shared, size: u32, alignment: u64) -> Option<ImageMemory> {
        if size == 0 {
            return None;
        }
        let pages = size.div_ceil(PAGE_BYTES);
        let tier = if alignment > u64::from(PAGE_BYTES) {
            None
        } else if pages <= SMALL_TIER.max_pages {
            Some(SMALL_TIER)
        } else if pages <= DIALOGUE_TIER.max_pages {
            Some(DIALOGUE_TIER)
        } else {
            None
        };
        let Some(tier) = tier else {
            // SAFETY: The device is live and size is rounded to the layout and block alignments.
            let block = unsafe { mem_block(shared.device, size, IMAGE_FLAGS) }?;
            return Some(ImageMemory {
                block,
                offset: 0,
                pages: 0,
            });
        };
        let mut pool = shared.image_pool.lock();
        for slab in pool.0.iter_mut() {
            if slab.tier.slab_pages == tier.slab_pages
                && let Some(first) = Self::place(&mut slab.occupied, pages)
            {
                return Some(ImageMemory {
                    block: slab.block,
                    offset: first * PAGE_BYTES,
                    pages,
                });
            }
        }
        // SAFETY: The retained device owns the page-aligned image block.
        let block = unsafe { mem_block(shared.device, tier.slab_pages * PAGE_BYTES, IMAGE_FLAGS) }?;
        let mut occupied = vec![false; tier.slab_pages as usize];
        let first = Self::place(&mut occupied, pages).expect("a fresh slab fits one tier image");
        pool.0.push(Slab { block, tier, occupied });
        Some(ImageMemory {
            block,
            offset: first * PAGE_BYTES,
            pages,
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
            let first = (memory.offset / PAGE_BYTES) as usize;
            slab.occupied[first..first + memory.pages as usize].fill(false);
            if slab.occupied.iter().any(|used| *used) {
                return;
            }
            pool.0.swap_remove(index);
        }
        // SAFETY: wgpu-hal retires all uses before destroy_texture and the last allocation owns the block.
        unsafe { destroy_block(memory.block) };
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
