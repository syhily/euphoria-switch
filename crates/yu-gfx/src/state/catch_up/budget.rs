use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FallbackReason {
    MissingField,

    TextUnavailable,

    Readback,
}

impl FallbackReason {
    pub const ALL: [Self; 3] = [Self::MissingField, Self::TextUnavailable, Self::Readback];

    pub const fn index(self) -> usize {
        match self {
            Self::MissingField => 0,
            Self::TextUnavailable => 1,
            Self::Readback => 2,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::MissingField => "missing_field",
            Self::TextUnavailable => "text_unavailable",
            Self::Readback => "readback",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CatchUpStats {
    pub attempts: u64,

    pub image_cache_hits: u64,

    pub text_cache_hits: u64,

    pub fallbacks: [u64; 3],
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
            fallbacks: std::array::from_fn(|index| self.fallbacks[index].saturating_sub(previous.fallbacks[index])),
        }
    }
}

#[derive(Default)]
pub(crate) struct CatchUpCounters {
    attempts: Cell<u64>,
    image_cache_hits: Cell<u64>,
    text_cache_hits: Cell<u64>,
    fallbacks: [Cell<u64>; 3],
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
            fallbacks,
        }
    }

    pub(crate) fn reset(&self) {
        self.attempts.set(0);
        self.image_cache_hits.set(0);
        self.text_cache_hits.set(0);
        for cell in &self.fallbacks {
            cell.set(0);
        }
    }
}
