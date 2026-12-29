use std::time::Duration;

use yu_engine::engine::Engine;
use yu_render::core::Surface;

pub const SUSPENDED_POLL_INTERVAL: Duration = Duration::from_millis(50);
pub const FRAME_INTERVAL: Duration = Duration::from_nanos(16_666_667);
pub const SPLASH_BRIGHT_PIXEL_THRESHOLD: u8 = 8;
pub const SPLASH_LIT_FRACTION_THRESHOLD: f32 = 0.005;
pub const SPLASH_MIN_HOLD_FRAMES: u64 = 3;
pub const SPLASH_MAX_HOLD_FRAMES: u64 = 900;

#[must_use]
pub fn surface_has_visible_content(surface: &Surface) -> bool {
    let total = surface.rgba.len() / 4;
    if total == 0 {
        return false;
    }
    let mut lit = 0usize;
    for pixel in surface.rgba.chunks_exact(4).step_by(16) {
        if pixel[0] > SPLASH_BRIGHT_PIXEL_THRESHOLD
            || pixel[1] > SPLASH_BRIGHT_PIXEL_THRESHOLD
            || pixel[2] > SPLASH_BRIGHT_PIXEL_THRESHOLD
        {
            lit += 1;
        }
    }
    let sampled = total.div_ceil(16).max(1);
    (lit as f32) / (sampled as f32) >= SPLASH_LIT_FRACTION_THRESHOLD
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplashGate {
    holding: bool,
    frames: u64,
}

impl SplashGate {
    #[must_use]
    pub const fn new(enabled: bool) -> Self {
        Self {
            holding: enabled,
            frames: 0,
        }
    }

    #[must_use]
    pub const fn holding(&self) -> bool {
        self.holding
    }

    pub fn observe(&mut self, surface: Option<&Surface>) -> bool {
        self.observe_visible(self.holding && surface.is_some_and(surface_has_visible_content))
    }

    pub fn observe_visible(&mut self, visible: bool) -> bool {
        if !self.holding {
            return false;
        }
        self.frames = self.frames.saturating_add(1);
        if (self.frames >= SPLASH_MIN_HOLD_FRAMES && visible) || self.frames >= SPLASH_MAX_HOLD_FRAMES {
            self.holding = false;
        }
        self.holding
    }

    pub fn force_release(&mut self) {
        self.holding = false;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopAction {
    Tick,
    Sleep(Duration),
    Break,
}

pub fn next_frame_delay(work_elapsed: Duration, frame_interval: Duration) -> Duration {
    frame_interval.saturating_sub(work_elapsed)
}

pub fn pre_tick(engine: &mut Engine, display_suspended: bool, quit_requested: bool) -> LoopAction {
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
    }
    LoopAction::Tick
}
