use std::time::Duration;

use yu_engine::engine::Engine;

pub const SUSPENDED_POLL_INTERVAL: Duration = Duration::from_millis(50);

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
