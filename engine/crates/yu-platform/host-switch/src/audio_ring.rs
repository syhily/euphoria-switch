use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) struct SpscRing {
    buffer: Box<[UnsafeCell<f32>]>,
    mask: usize,
    written: AtomicU64,
    read: AtomicU64,
}

impl SpscRing {
    pub(crate) fn new(capacity_samples: usize) -> Self {
        let capacity = capacity_samples.next_power_of_two().max(1024);
        Self {
            buffer: (0..capacity)
                .map(|_| UnsafeCell::new(0.0))
                .collect::<Vec<_>>()
                .into_boxed_slice(),
            mask: capacity - 1,
            written: AtomicU64::new(0),
            read: AtomicU64::new(0),
        }
    }

    pub(crate) fn capacity(&self) -> usize {
        self.buffer.len()
    }

    pub(crate) fn level(&self) -> usize {
        let written = self.written.load(Ordering::Acquire);
        let read = self.read.load(Ordering::Acquire);
        written.saturating_sub(read) as usize
    }

    pub(crate) fn push(&self, samples: &[f32]) -> usize {
        let written = self.written.load(Ordering::Relaxed);
        let read = self.read.load(Ordering::Acquire);
        let free = self.capacity() - written.saturating_sub(read) as usize;
        let take = samples.len().min(free);
        for (index, sample) in samples[..take].iter().enumerate() {
            unsafe {
                *self.buffer[(written as usize + index) & self.mask].get() = *sample;
            }
        }
        self.written.store(written + take as u64, Ordering::Release);
        take
    }

    pub(crate) fn discard_all(&self) {
        let written = self.written.load(Ordering::Acquire);
        self.read.fetch_max(written, Ordering::Release);
    }

    pub(crate) fn pop_into(&self, out: &mut [f32]) -> usize {
        let read = self.read.load(Ordering::Relaxed);
        let written = self.written.load(Ordering::Acquire);
        let take = out.len().min(written.saturating_sub(read) as usize);
        for (index, slot) in out[..take].iter_mut().enumerate() {
            *slot = unsafe { *self.buffer[(read as usize + index) & self.mask].get() };
        }
        out[take..].fill(0.0);
        self.read.store(read + take as u64, Ordering::Release);
        take
    }
}

// The producer exclusively writes unpublished slots; the consumer exclusively reads published slots.
unsafe impl Send for SpscRing {}
unsafe impl Sync for SpscRing {}

#[cfg(test)]
mod tests {
    use super::SpscRing;

    #[test]
    fn ring_preserves_samples_across_wrap_and_fills_underrun_with_silence() {
        let ring = SpscRing::new(1024);
        let first = (0..900).map(|value| value as f32).collect::<Vec<_>>();
        assert_eq!(ring.push(&first), first.len());
        let mut consumed = [0.0; 800];
        assert_eq!(ring.pop_into(&mut consumed), consumed.len());
        assert_eq!(consumed, first[..800]);

        let second = (900..1400).map(|value| value as f32).collect::<Vec<_>>();
        assert_eq!(ring.push(&second), second.len());
        let mut wrapped = [0.0; 700];
        assert_eq!(ring.pop_into(&mut wrapped), 600);
        assert_eq!(&wrapped[..100], &first[800..]);
        assert_eq!(&wrapped[100..600], &second);
        assert!(wrapped[600..].iter().all(|sample| *sample == 0.0));
        assert_eq!(ring.level(), 0);

        ring.push(&[1.0, 2.0, 3.0]);
        ring.discard_all();
        assert_eq!(ring.level(), 0);
        let mut discarded = [1.0; 3];
        assert_eq!(ring.pop_into(&mut discarded), 0);
        assert_eq!(discarded, [0.0; 3]);
    }
}
