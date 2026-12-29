use std::time::Instant;

use yu_model::clock::HostClock;

use crate::CliResult;
use crate::engine::Engine;
use crate::engine::RenderedFrame;

const MAX_LOGIC_STEPS_PER_TICK: u32 = 8;

pub struct RealtimeClock {
    pub(super) last_tick: Instant,
    pub(super) elapsed_us: u64,
    pub(super) logic_carry_us: u64,
    pub last_ms: u32,
}

impl RealtimeClock {
    pub fn new(now: Instant) -> Self {
        Self {
            last_tick: now,
            elapsed_us: 0,
            logic_carry_us: 0,
            last_ms: 0,
        }
    }

    pub fn advance(&mut self, now: Instant) -> (u32, u32) {
        let delta_us = now.saturating_duration_since(self.last_tick).as_micros() as u64;
        self.last_tick = now;
        self.elapsed_us = self.elapsed_us.saturating_add(delta_us);
        let now_ms = (self.elapsed_us / 1000) as u32;
        let delta_ms = now_ms.saturating_sub(self.last_ms);
        self.last_ms = now_ms;
        (now_ms, delta_ms)
    }

    pub fn reset(&mut self, now: Instant) {
        self.last_tick = now;
        self.logic_carry_us = 0;
    }
}

impl Engine {
    pub fn tick_realtime(&mut self) -> CliResult<RenderedFrame> {
        self.tick_realtime_at(Instant::now())
    }

    pub fn tick_realtime_at(&mut self, now: Instant) -> CliResult<RenderedFrame> {
        let prev_elapsed_us = self.clock.elapsed_us;
        let (now_ms, delta_ms) = self.clock.advance(now);
        let delta_us = self.clock.elapsed_us.saturating_sub(prev_elapsed_us);
        let (fps, skip_enabled) = self
            .vm
            .as_ref()
            .map_or((60, false), |vm| (vm.fps().max(1), vm.fps_skip()));
        if !skip_enabled {
            self.clock.logic_carry_us = 0;
            if let Some(vm) = self.vm.as_mut() {
                vm.set_live_clock(Some(HostClock::new(now, now_ms)));
            }
            let result = self.tick_inner(now_ms, delta_ms);
            self.timeline.prune_before(self.frame);
            return result;
        }

        let step_us = 1_000_000u64 / u64::from(fps);
        self.clock.logic_carry_us = self.clock.logic_carry_us.saturating_add(delta_us);
        let raw_steps = self.clock.logic_carry_us / step_us;
        if raw_steps == 0 {
            self.timeline.prune_before(self.frame);
            if let (Some(surface), Some(_)) = (self.last_surface.as_ref(), self.last_render_out.as_ref()) {
                let mut report = self.last_report.clone();
                report.rendered = false;
                report.clock_ms = now_ms;
                return Ok(RenderedFrame {
                    surface: std::sync::Arc::clone(surface),
                    report,
                });
            }
            self.clock.logic_carry_us = 0;
            let result = self.tick_inner(now_ms, delta_ms);
            self.timeline.prune_before(self.frame);
            return result;
        }
        let steps = raw_steps.min(u64::from(MAX_LOGIC_STEPS_PER_TICK)) as u32;
        self.clock.logic_carry_us = self.clock.logic_carry_us.saturating_sub(u64::from(steps) * step_us);
        if raw_steps > u64::from(MAX_LOGIC_STEPS_PER_TICK) {
            self.clock.logic_carry_us = self.clock.logic_carry_us.min(step_us);
        }

        let mut i = 0u32;
        while i + 1 < steps {
            if let Some(vm) = self.vm.as_mut() {
                vm.set_live_clock(None);
            }
            let sub_now_ms = now_ms.wrapping_sub((u64::from(steps - 1 - i) * step_us / 1000) as u32);
            self.tick_logic_step(sub_now_ms)?;
            i += 1;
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
}
