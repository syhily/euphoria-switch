use std::time::Instant;

use yu_model::clock::HostClock;
use yu_model::clock::HostLocalTime;

use crate::CliResult;
use crate::engine::Engine;
use crate::engine::RenderSink;
use crate::engine::RenderedFrame;

pub struct RealtimeClock {
    pub(super) last_tick: Instant,
    pub(super) elapsed_us: u64,
    pub last_ms: u32,
}

impl RealtimeClock {
    pub fn new(now: Instant) -> Self {
        Self {
            last_tick: now,
            elapsed_us: 0,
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
    }
}

impl Engine {
    pub fn tick_realtime(&mut self) -> CliResult<RenderedFrame> {
        self.tick_realtime_at(Instant::now())
    }

    pub fn tick_realtime_at(&mut self, now: Instant) -> CliResult<RenderedFrame> {
        let (now_ms, delta_ms) = self.clock.advance(now);
        self.tick_realtime_inner(now, now_ms, delta_ms, RenderSink::Offscreen)
    }

    pub fn tick_realtime_skip_render(&mut self) -> CliResult<()> {
        self.tick_realtime_skip_render_at(Instant::now())
    }

    pub fn tick_realtime_skip_render_at(&mut self, now: Instant) -> CliResult<()> {
        let (now_ms, delta_ms) = self.clock.advance(now);
        self.tick_realtime_inner(now, now_ms, delta_ms, RenderSink::Skip)
            .map(|_| ())
    }

    fn tick_realtime_inner(
        &mut self,
        now: Instant,
        now_ms: u32,
        delta_ms: u32,
        sink: RenderSink,
    ) -> CliResult<RenderedFrame> {
        if let Some(vm) = self.vm.as_mut() {
            vm.clock.set_live_clock(Some(HostClock::new(now, now_ms)));
        }
        let result = self.tick_inner(now_ms, delta_ms, sink);
        self.input.timeline.prune_before(self.frame);
        result
    }

    pub fn script_fps_skip(&self) -> Option<(u32, bool)> {
        self.vm.as_ref().map(|vm| (vm.clock.fps().max(1), vm.clock.fps_skip()))
    }

    pub fn reset_realtime_clock(&mut self) {
        self.clock.reset(Instant::now());
    }
}

pub fn local_now() -> Option<HostLocalTime> {
    let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    HostLocalTime::new(
        now.year() as i64,
        u8::from(now.month()) as i64,
        now.day() as i64,
        now.hour() as i64,
        now.minute() as i64,
        now.second() as i64,
        now.millisecond() as i64,
    )
}
