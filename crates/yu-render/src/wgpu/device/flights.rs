use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;

use crate::wgpu::device::GpuContext;

pub(crate) const MAX_IN_FLIGHT: usize = 6;

const IN_FLIGHT_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(crate) struct Flights {
    pending: Mutex<VecDeque<(wgpu::SubmissionIndex, Instant)>>,

    peak_pending: AtomicUsize,

    max_lag_us: AtomicU64,

    waits: AtomicU64,

    wait_us: AtomicU64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QueueFlights {
    pub pending: usize,

    pub peak_pending: usize,

    pub max_lag_us: u64,

    pub waits: u64,

    pub wait_us: u64,
}

impl Flights {
    fn len(&self) -> usize {
        self.pending.lock().map_or(0, |pending| pending.len())
    }

    fn note_submitted(&self, index: Option<wgpu::SubmissionIndex>) {
        let Some(index) = index else {
            return;
        };
        let mut pending = self.pending.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        pending.push_back((index, Instant::now()));
        let peak = pending.len();
        drop(pending);
        self.peak_pending.fetch_max(peak, Ordering::Relaxed);
    }

    fn note_completed(&self) {
        let started = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .pop_front()
            .map(|(_, started)| started);
        if let Some(started) = started {
            self.max_lag_us
                .fetch_max(started.elapsed().as_micros() as u64, Ordering::Relaxed);
        }
    }

    fn throttle(&self, device: &wgpu::Device) {
        while self.len() >= MAX_IN_FLIGHT {
            let Some(oldest) = self
                .pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .front()
                .map(|(index, _)| index.clone())
            else {
                return;
            };
            self.waits.fetch_add(1, Ordering::Relaxed);
            let started = Instant::now();
            let waited = device.poll(wgpu::PollType::Wait {
                submission_index: Some(oldest.clone()),
                timeout: Some(IN_FLIGHT_TIMEOUT),
            });
            if let Err(error) = waited {
                log::warn!(target: "yu-render", "[wgpu] waiting for submission {oldest:?} failed: {error}");
                return;
            }
            self.wait_us
                .fetch_add(started.elapsed().as_micros() as u64, Ordering::Relaxed);
        }
    }

    pub(crate) fn snapshot(&self) -> QueueFlights {
        QueueFlights {
            pending: self.len(),
            peak_pending: self.peak_pending.load(Ordering::Relaxed),
            max_lag_us: self.max_lag_us.load(Ordering::Relaxed),
            waits: self.waits.load(Ordering::Relaxed),
            wait_us: self.wait_us.load(Ordering::Relaxed),
        }
    }
}

impl GpuContext {
    pub fn submit(&self, buffers: impl IntoIterator<Item = wgpu::CommandBuffer>) -> Option<wgpu::SubmissionIndex> {
        self.flights.throttle(&self.device);
        let index = self.queue.submit(buffers);
        self.flights.note_submitted(index.clone());
        if index.is_some() {
            let flights = Arc::clone(&self.flights);
            self.queue.on_submitted_work_done(move || flights.note_completed());
        }
        index
    }

    pub fn queue_flights(&self) -> QueueFlights {
        self.flights.snapshot()
    }
}
