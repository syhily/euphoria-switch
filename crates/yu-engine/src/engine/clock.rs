use super::*;

pub struct RealtimeClock {
    pub(super) last_tick: Instant,

    pub(super) elapsed_us: u64,

    pub last_ms: u32,

    pub cap_ms: Option<u32>,

    pub dropped_total_ms: u64,

    pub dropped_frames: u64,
}

impl RealtimeClock {
    pub fn new(now: Instant) -> Self {
        Self {
            last_tick: now,
            elapsed_us: 0,
            last_ms: 0,
            cap_ms: None,
            dropped_total_ms: 0,
            dropped_frames: 0,
        }
    }

    pub fn advance(&mut self, now: Instant) -> (u32, u32, u32) {
        let mut delta_us = now.saturating_duration_since(self.last_tick).as_micros() as u64;
        self.last_tick = now;
        let mut dropped_us = 0u64;
        if let Some(cap) = self.cap_ms {
            let max_us = u64::from(cap.max(1)) * 1000;
            if delta_us > max_us {
                dropped_us = delta_us - max_us;
                delta_us = max_us;
            }
        }
        self.elapsed_us = self.elapsed_us.saturating_add(delta_us);
        let now_ms = (self.elapsed_us / 1000) as u32;
        let delta_ms = now_ms.saturating_sub(self.last_ms);
        self.last_ms = now_ms;
        let dropped_ms = (dropped_us / 1000) as u32;
        if dropped_ms > 0 {
            self.dropped_total_ms = self.dropped_total_ms.saturating_add(u64::from(dropped_ms));
            self.dropped_frames = self.dropped_frames.saturating_add(1);
        }
        (now_ms, delta_ms, dropped_ms)
    }

    pub fn reset(&mut self, now: Instant) {
        self.last_tick = now;
    }
}
