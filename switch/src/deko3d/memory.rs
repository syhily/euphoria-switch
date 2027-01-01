use core::sync::atomic::AtomicUsize;
use core::sync::atomic::Ordering;

use parking_lot::Mutex;

use crate::deko3d::ffi::DkMemBlock;
use crate::deko3d::ffi::DkMemBlockFlags_Code;
use crate::deko3d::ffi::DkMemBlockFlags_Image;
use crate::deko3d::ffi::dkMemBlockDestroy;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryStats {
    pub image_blocks: usize,

    pub image_bytes: usize,

    pub buffer_blocks: usize,

    pub buffer_bytes: usize,

    pub code_blocks: usize,

    pub code_bytes: usize,

    pub command_blocks: usize,

    pub command_bytes: usize,

    pub image_descriptors: usize,

    pub sampler_descriptors: usize,

    pub peak_blocks: usize,

    pub peak_bytes: usize,
}

impl MemoryStats {
    pub fn blocks(&self) -> usize {
        self.image_blocks + self.buffer_blocks + self.code_blocks + self.command_blocks
    }

    pub fn bytes(&self) -> usize {
        self.image_bytes + self.buffer_bytes + self.code_bytes + self.command_bytes
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlockKind {
    Image,

    Buffer,

    Code,

    Command,
}

pub(crate) fn classify(flags: u32) -> BlockKind {
    if flags & DkMemBlockFlags_Image != 0 {
        BlockKind::Image
    } else if flags & DkMemBlockFlags_Code != 0 {
        BlockKind::Code
    } else {
        BlockKind::Buffer
    }
}

struct Counters {
    live: Mutex<std::collections::BTreeMap<usize, (u32, BlockKind)>>,

    image_blocks: AtomicUsize,

    image_bytes: AtomicUsize,

    buffer_blocks: AtomicUsize,

    buffer_bytes: AtomicUsize,

    code_blocks: AtomicUsize,

    code_bytes: AtomicUsize,

    command_blocks: AtomicUsize,

    command_bytes: AtomicUsize,

    image_descriptors: AtomicUsize,

    sampler_descriptors: AtomicUsize,

    peak_blocks: AtomicUsize,

    peak_bytes: AtomicUsize,
}

impl Counters {
    const fn new() -> Self {
        Self {
            live: Mutex::new(std::collections::BTreeMap::new()),
            image_blocks: AtomicUsize::new(0),
            image_bytes: AtomicUsize::new(0),
            buffer_blocks: AtomicUsize::new(0),
            buffer_bytes: AtomicUsize::new(0),
            code_blocks: AtomicUsize::new(0),
            code_bytes: AtomicUsize::new(0),
            command_blocks: AtomicUsize::new(0),
            command_bytes: AtomicUsize::new(0),
            image_descriptors: AtomicUsize::new(0),
            sampler_descriptors: AtomicUsize::new(0),
            peak_blocks: AtomicUsize::new(0),
            peak_bytes: AtomicUsize::new(0),
        }
    }

    fn pair(&self, kind: BlockKind) -> (&AtomicUsize, &AtomicUsize) {
        match kind {
            BlockKind::Image => (&self.image_blocks, &self.image_bytes),
            BlockKind::Buffer => (&self.buffer_blocks, &self.buffer_bytes),
            BlockKind::Code => (&self.code_blocks, &self.code_bytes),
            BlockKind::Command => (&self.command_blocks, &self.command_bytes),
        }
    }
}

static COUNTERS: Counters = Counters::new();

pub fn memory_stats() -> MemoryStats {
    MemoryStats {
        image_blocks: COUNTERS.image_blocks.load(Ordering::Relaxed),
        image_bytes: COUNTERS.image_bytes.load(Ordering::Relaxed),
        buffer_blocks: COUNTERS.buffer_blocks.load(Ordering::Relaxed),
        buffer_bytes: COUNTERS.buffer_bytes.load(Ordering::Relaxed),
        code_blocks: COUNTERS.code_blocks.load(Ordering::Relaxed),
        code_bytes: COUNTERS.code_bytes.load(Ordering::Relaxed),
        command_blocks: COUNTERS.command_blocks.load(Ordering::Relaxed),
        command_bytes: COUNTERS.command_bytes.load(Ordering::Relaxed),
        image_descriptors: COUNTERS.image_descriptors.load(Ordering::Relaxed),
        sampler_descriptors: COUNTERS.sampler_descriptors.load(Ordering::Relaxed),
        peak_blocks: COUNTERS.peak_blocks.load(Ordering::Relaxed),
        peak_bytes: COUNTERS.peak_bytes.load(Ordering::Relaxed),
    }
}

pub(crate) fn note_created(block: DkMemBlock, size: u32, flags: u32, kind: BlockKind) {
    let _ = flags;
    COUNTERS.live.lock().insert(block as usize, (size, kind));
    let (blocks, bytes) = COUNTERS.pair(kind);
    blocks.fetch_add(1, Ordering::Relaxed);
    bytes.fetch_add(size as usize, Ordering::Relaxed);
    let stats = memory_stats();
    COUNTERS.peak_blocks.fetch_max(stats.blocks(), Ordering::Relaxed);
    COUNTERS.peak_bytes.fetch_max(stats.bytes(), Ordering::Relaxed);
}

pub(crate) unsafe fn destroy_block(block: DkMemBlock) {
    if block.is_null() {
        return;
    }
    if let Some((size, kind)) = COUNTERS.live.lock().remove(&(block as usize)) {
        let (blocks, bytes) = COUNTERS.pair(kind);
        blocks.fetch_sub(1, Ordering::Relaxed);
        bytes.fetch_sub(size as usize, Ordering::Relaxed);
    }
    // SAFETY: The caller owns `block` and destroys it exactly once after its last GPU use.
    unsafe { dkMemBlockDestroy(block) };
}

pub(crate) enum DescriptorKind {
    Image,

    Sampler,
}

pub(crate) fn note_descriptor(kind: DescriptorKind, delta: i64) {
    let counter = match kind {
        DescriptorKind::Image => &COUNTERS.image_descriptors,
        DescriptorKind::Sampler => &COUNTERS.sampler_descriptors,
    };
    if delta >= 0 {
        counter.fetch_add(delta as usize, Ordering::Relaxed);
    } else {
        counter.fetch_sub(delta.unsigned_abs() as usize, Ordering::Relaxed);
    }
}
