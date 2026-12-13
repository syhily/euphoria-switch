//! Startup progress on stderr. Stages take one line each; a long loop redraws a single line on a
//! terminal and reports every fiftieth step when stderr is redirected. Nothing prints until
//! `begin` names the work on the current thread.
use std::cell::RefCell;
use std::io::IsTerminal;
use std::time::{Duration, Instant};

struct State {
    reason: String,
    start: Instant,
    terminal: bool,
    live: bool,
    shown: Instant,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

const INTERVAL: Duration = Duration::from_millis(120);
const WIDTH: usize = 110;

/// Name the work that the following stages belong to.
pub(super) fn begin(reason: &str) {
    STATE.with(|cell| {
        *cell.borrow_mut() = Some(State {
            reason: reason.to_owned(),
            start: Instant::now(),
            terminal: std::io::stderr().is_terminal(),
            live: false,
            shown: Instant::now(),
        });
    });
}

/// Print a stage and close any line a loop left on screen.
pub(super) fn stage(text: impl std::fmt::Display) {
    with(|state| {
        close(state);
        let text: String = text.to_string();
        eprintln!("[{} {}] {}", state.reason, elapsed(state), clip(&text));
        state.shown = Instant::now();
    });
}

/// Advance the line of a loop that has `total` steps of similar cost.
pub(super) fn tick(done: usize, total: usize, detail: impl std::fmt::Display) {
    with(|state| {
        let now = Instant::now();
        if state.terminal {
            if done != total && now.duration_since(state.shown) < INTERVAL {
                return;
            }
            let text = format!(
                "[{} {}] {done}/{total} {}",
                state.reason,
                elapsed(state),
                detail
            );
            eprint!("\r\x1b[K{}", clip(&text));
            state.live = true;
        } else if done > 0 && (done.is_multiple_of(50) || done == total) {
            let text = format!(
                "[{} {}] {done}/{total} {}",
                state.reason,
                elapsed(state),
                detail
            );
            eprintln!("{}", clip(&text));
        }
        state.shown = now;
    });
}

/// Seconds since `begin`, when progress is being reported.
pub(super) fn seconds() -> Option<f32> {
    STATE.with(|cell| {
        cell.borrow()
            .as_ref()
            .map(|state| state.start.elapsed().as_secs_f32())
    })
}

/// Move off a line a loop left on screen so that a message which follows is not appended to it.
pub(super) fn newline() {
    with(close);
}

fn close(state: &mut State) {
    if state.live {
        eprintln!();
        state.live = false;
    }
}

fn with(report: impl FnOnce(&mut State)) {
    STATE.with(|cell| {
        if let Some(state) = cell.borrow_mut().as_mut() {
            report(state);
        }
    });
}

fn elapsed(state: &State) -> String {
    format!("{:.1}s", state.start.elapsed().as_secs_f32())
}

fn clip(text: &str) -> String {
    let mut out: String = text
        .chars()
        .filter(|c| !c.is_control())
        .take(WIDTH)
        .collect();
    if text.chars().count() > WIDTH {
        out.push('…');
    }
    out
}
