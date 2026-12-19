use std::time::Instant;

use yu_model::clock::HostClock;
use yu_model::input::InputTimeline;

use crate::CliResult;
use crate::engine::Engine;
use crate::engine::RenderedFrame;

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

impl Engine {
    pub fn tick_realtime(&mut self) -> CliResult<RenderedFrame> {
        self.tick_realtime_at(Instant::now())
    }
    pub fn tick_realtime_at(&mut self, now: Instant) -> CliResult<RenderedFrame> {
        let (now_ms, delta_ms, dropped_ms) = self.clock.advance(now);
        self.last_clock_drop_ms = dropped_ms;
        if dropped_ms > 0 && (self.clock.dropped_frames <= 3 || self.clock.dropped_frames % 600 == 0) {
            log::warn!(
                target: "yu-cli::engine",
                "[clock] explicit max_step cap dropped {dropped_ms}ms this frame; {}ms / {} frames total —— \
                 this path lets animation fall behind real time; debug only",
                self.clock.dropped_total_ms,
                self.clock.dropped_frames
            );
        }

        if let Some(vm) = self.vm.as_mut() {
            vm.set_live_clock(Some(HostClock::new(now, now_ms)));
        }
        let result = self.tick_inner(now_ms, delta_ms);
        self.timeline.prune_before(self.frame);
        result
    }
    pub fn reset_realtime_clock(&mut self) {
        self.clock.reset(Instant::now());
    }
    pub fn set_max_step_ms(&mut self, ms: u32) {
        self.clock.cap_ms = Some(ms.max(1));
    }
    pub fn clear_max_step_ms(&mut self) {
        self.clock.cap_ms = None;
    }
    pub fn max_step_ms(&self) -> u32 {
        self.clock.cap_ms.unwrap_or(0)
    }
    pub fn clock_dropped_ms(&self) -> u64 {
        self.clock.dropped_total_ms
    }
    pub fn set_pump_cap(&mut self, cap: Option<usize>) {
        if let Some(vm) = self.vm.as_mut() {
            vm.set_pump_cap(cap);
        }
    }
    pub fn set_timeline(&mut self, timeline: InputTimeline) {
        self.timeline = timeline;
        self.held.clear();
        self.pressed_for.clear();
        self.deferred_release.clear();
        self.pulses.clear();
    }
}
