use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicU64, Ordering};

pub struct SpscRing {
    buffer: Box<[UnsafeCell<f32>]>,
    mask: usize,
    written: AtomicU64,
    read: AtomicU64,
}

impl SpscRing {
    pub fn new(capacity_samples: usize) -> Self {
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

    pub fn level(&self) -> usize {
        let written = self.written.load(Ordering::Acquire);
        let read = self.read.load(Ordering::Acquire);
        written.saturating_sub(read) as usize
    }

    pub fn push(&self, samples: &[f32]) -> usize {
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

    pub fn discard_all(&self) {
        let written = self.written.load(Ordering::Acquire);
        self.read.fetch_max(written, Ordering::Release);
    }

    pub fn pop_into(&self, out: &mut [f32]) -> usize {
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

unsafe impl Send for SpscRing {}
unsafe impl Sync for SpscRing {}
