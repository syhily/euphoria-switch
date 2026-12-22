use std::time::Duration;
use std::time::Instant;

use yu_engine::engine::Engine;

pub const FRAME_INTERVAL_60HZ: Duration = Duration::from_nanos(16_666_667);
pub const SUSPENDED_POLL_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopAction {
    Tick,
    Sleep(Duration),
    Break,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FramePace {
    Sleep(Duration),
    Yield,
}

pub struct AppLoop {
    frame_interval: Duration,
    next_frame: Instant,
}

impl AppLoop {
    pub fn new(now: Instant) -> Self {
        Self {
            frame_interval: FRAME_INTERVAL_60HZ,
            next_frame: now,
        }
    }

    pub fn pre_tick(
        &mut self,
        engine: &mut Engine,
        display_suspended: bool,
        quit_requested: bool,
        now: Instant,
    ) -> LoopAction {
        if quit_requested || engine.lifecycle().is_terminal() {
            return LoopAction::Break;
        }
        if display_suspended {
            if !engine.is_suspended() {
                engine.set_host_suspended(true);
            }
            return LoopAction::Sleep(SUSPENDED_POLL_INTERVAL);
        }
        if engine.is_suspended() {
            engine.set_host_suspended(false);
            self.next_frame = now;
        }
        LoopAction::Tick
    }

    pub fn pace_after_present(&mut self, requires_frame_pacing: bool, now: Instant) -> FramePace {
        if requires_frame_pacing {
            self.next_frame += self.frame_interval;
            if self.next_frame > now {
                FramePace::Sleep(self.next_frame - now)
            } else {
                self.next_frame = now;
                FramePace::Yield
            }
        } else {
            FramePace::Yield
        }
    }
}
