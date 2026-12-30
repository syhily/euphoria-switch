use std::time::Duration;

use yu_engine::engine::Engine;
use yu_render::core::Surface;

pub const SUSPENDED_POLL_INTERVAL: Duration = Duration::from_millis(50);
pub const HOST_FPS: u32 = 60;
pub const SPLASH_BRIGHT_PIXEL_THRESHOLD: u8 = 8;
pub const SPLASH_LIT_FRACTION_THRESHOLD: f32 = 0.005;
pub const SPLASH_MIN_HOLD_FRAMES: u64 = 3;
pub const SPLASH_MAX_HOLD_FRAMES: u64 = 30;

// Official frame pacing (0x41aa70): period is `0x3e80000 / fps` in 16.16 fixed-point ms
// (`0x3e80000` = 1000 ms << 16); a frame that finishes early sleeps the remainder; a frame that
// overruns by at least three periods (and less than the 250 ms reset threshold, 0xfa) skips the
// next present when `FPS[SKIP]` is set, while VM/state/logic frames keep advancing every tick.
const FULL_MS_Q16: u64 = 1000 << 16;
const RESET_EXCESS_Q16: u64 = 250 << 16;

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

fn target_q16(fps: u32) -> u64 {
    FULL_MS_Q16 / u64::from(fps.max(1))
}

fn duration_q16(elapsed: Duration) -> u64 {
    let q = elapsed.as_nanos().saturating_mul(65_536) / 1_000_000;
    u64::try_from(q).unwrap_or(u64::MAX)
}

fn q16_to_duration(q16: u64) -> Duration {
    let nanos = u128::from(q16) * 1_000_000 / 65_536;
    Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
}

#[must_use]
pub fn frame_target(fps: u32) -> Duration {
    q16_to_duration(target_q16(fps))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaceStep {
    pub skip_next: bool,
    pub sleep: Duration,
    pub reset: bool,
}

#[must_use]
pub fn decide(fps: u32, skip_enabled: bool, elapsed: Duration) -> PaceStep {
    let target = target_q16(fps);
    let elapsed_q16 = duration_q16(elapsed);
    if elapsed_q16 < target {
        return PaceStep {
            skip_next: false,
            sleep: q16_to_duration(target - elapsed_q16),
            reset: false,
        };
    }
    let excess = elapsed_q16 - target;
    if excess >= RESET_EXCESS_Q16 {
        return PaceStep {
            skip_next: false,
            sleep: Duration::ZERO,
            reset: true,
        };
    }
    PaceStep {
        skip_next: skip_enabled && excess >= target.saturating_mul(3),
        sleep: Duration::ZERO,
        reset: false,
    }
}

#[derive(Debug, Clone, Default)]
pub struct FramePacer {
    skip_next: bool,
}

impl FramePacer {
    #[must_use]
    pub fn pending_skip(&self) -> bool {
        self.skip_next
    }

    pub fn take_skip(&mut self) -> bool {
        std::mem::take(&mut self.skip_next)
    }

    pub fn clear_pending(&mut self) {
        self.skip_next = false;
    }

    pub fn finish_frame(&mut self, fps: u32, skip_enabled: bool, elapsed: Duration) -> PaceStep {
        let step = decide(fps, skip_enabled, elapsed);
        self.skip_next = step.skip_next;
        step
    }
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
