use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatchUpBudget {
    pub max_canvas_pixels: u32,

    pub max_pixel_ops: u64,

    pub max_depth: u8,
}

impl Default for CatchUpBudget {
    fn default() -> Self {
        Self {
            max_canvas_pixels: 1_000_000,
            max_pixel_ops: 4_000_000,
            max_depth: 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FallbackReason {
    CanvasBudget,
    PixelOpBudget,
    Depth,
    HistoryLost,
    NoKernel,
    SnapshotSource,
    ExternalSource,
    MissingField,
    TextUnavailable,
}

impl FallbackReason {
    pub const ALL: [Self; 9] = [
        Self::CanvasBudget,
        Self::PixelOpBudget,
        Self::Depth,
        Self::HistoryLost,
        Self::NoKernel,
        Self::SnapshotSource,
        Self::ExternalSource,
        Self::MissingField,
        Self::TextUnavailable,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::CanvasBudget => 0,
            Self::PixelOpBudget => 1,
            Self::Depth => 2,
            Self::HistoryLost => 3,
            Self::NoKernel => 4,
            Self::SnapshotSource => 5,
            Self::ExternalSource => 6,
            Self::MissingField => 7,
            Self::TextUnavailable => 8,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::CanvasBudget => "canvas_budget",
            Self::PixelOpBudget => "pixel_op_budget",
            Self::Depth => "depth",
            Self::HistoryLost => "history_lost",
            Self::NoKernel => "no_kernel",
            Self::SnapshotSource => "snapshot_source",
            Self::ExternalSource => "external_source",
            Self::MissingField => "missing_field",
            Self::TextUnavailable => "text_unavailable",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CatchUpStats {
    pub attempts: u64,

    pub image_cache_hits: u64,

    pub text_cache_hits: u64,

    pub pixel_ops: u64,

    pub fallbacks: [u64; 9],
}

impl CatchUpStats {
    pub fn fallbacks(&self, reason: FallbackReason) -> u64 {
        self.fallbacks[reason.index()]
    }

    pub fn since(&self, previous: &Self) -> Self {
        Self {
            attempts: self.attempts.saturating_sub(previous.attempts),
            image_cache_hits: self.image_cache_hits.saturating_sub(previous.image_cache_hits),
            text_cache_hits: self.text_cache_hits.saturating_sub(previous.text_cache_hits),
            pixel_ops: self.pixel_ops.saturating_sub(previous.pixel_ops),
            fallbacks: std::array::from_fn(|index| self.fallbacks[index].saturating_sub(previous.fallbacks[index])),
        }
    }
}

#[derive(Default)]
pub(crate) struct CatchUpCounters {
    attempts: Cell<u64>,
    image_cache_hits: Cell<u64>,
    text_cache_hits: Cell<u64>,
    pixel_ops: Cell<u64>,
    fallbacks: [Cell<u64>; 9],
}

impl CatchUpCounters {
    pub(crate) fn bump_attempt(&self) {
        self.attempts.set(self.attempts.get().wrapping_add(1));
    }

    pub(crate) fn bump_image_hit(&self) {
        self.image_cache_hits.set(self.image_cache_hits.get().wrapping_add(1));
    }

    pub(crate) fn bump_text_hit(&self) {
        self.text_cache_hits.set(self.text_cache_hits.get().wrapping_add(1));
    }

    pub(crate) fn add_pixel_ops(&self, pixels: u64) {
        self.pixel_ops.set(self.pixel_ops.get().wrapping_add(pixels));
    }

    pub(crate) fn bump_fallback(&self, reason: FallbackReason) {
        let cell = &self.fallbacks[reason.index()];
        cell.set(cell.get().wrapping_add(1));
    }

    pub(crate) fn snapshot(&self) -> CatchUpStats {
        let fallbacks = self.fallbacks.each_ref().map(|cell| cell.get());
        CatchUpStats {
            attempts: self.attempts.get(),
            image_cache_hits: self.image_cache_hits.get(),
            text_cache_hits: self.text_cache_hits.get(),
            pixel_ops: self.pixel_ops.get(),
            fallbacks,
        }
    }

    pub(crate) fn reset(&self) {
        self.attempts.set(0);
        self.image_cache_hits.set(0);
        self.text_cache_hits.set(0);
        self.pixel_ops.set(0);
        for cell in &self.fallbacks {
            cell.set(0);
        }
    }
}
