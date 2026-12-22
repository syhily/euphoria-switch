#![allow(clippy::unwrap_used)]

use yu_host::pointer::CursorInput;
use yu_host::pointer::CursorState;
use yu_host::pointer::cursor_frame;
use yu_model::input::InputSettings;
use yu_test_support::evidence;
use yu_test_support::evidence::get;
use yu_test_support::evidence::int;

#[test]
fn frame_loop_cursor_vectors_drive_cursor_frame() {
    let ev = evidence!("p2_mouse_vectors.flat.tsv");
    let mut names: Vec<String> = Vec::new();
    for (path, _) in &ev {
        if let Some(rest) = path.strip_prefix("frame_loop.")
            && let Some((name, _)) = rest.split_once('.')
            && names.last().map(String::as_str) != Some(name)
        {
            names.push(name.to_string());
        }
    }
    assert_eq!(names.len(), 36);
    for name in &names {
        let prefix = format!("frame_loop.{name}");
        let row = |key: &str| get(&ev, &format!("{prefix}.{key}"));
        let flag = |key: &str| match row(key) {
            "true" => true,
            "false" => false,
            value => int(value) != 0,
        };
        let state = CursorState {
            shown: flag("state.shown"),
            awake: int(row("state.awake")) != 0,
            wake_ms: int(row("state.wake")) as u64,
        };
        let counter = |code: usize| -> i64 {
            ev.iter()
                .find(|(p, _)| p == &format!("{prefix}.state.counters.{code}"))
                .map_or(0, |(_, v)| int(v))
        };
        let settings = InputSettings {
            mouse_mode: if int(row("state.autohide")) != 0 { 1 } else { 0 },
            mouse_time_ms: int(row("state.time")),
            move_reactive: int(row("state.move")) != 0,
            click_reactive: int(row("state.click")) != 0,
            wheel_reactive: int(row("state.wheel")) != 0,
            ..Default::default()
        };
        let input = CursorInput {
            keyboard: counter(0) > 0,
            key_flag: int(row("state.key_flag")) != 0,
            mouse_moved: int(row("state.moved")) != 0,
            move_counter: counter(7),
            click_counters: [counter(1), counter(2), counter(4)],
            wheel_counters: [counter(5), counter(6)],
        };
        let now = int(row("state.now")) as u64;
        let out = cursor_frame(&settings, state, input, now);
        assert_eq!(out.state.shown, int(row("cursor_shown_59675c")) != 0, "{name} shown");
        assert_eq!(i64::from(out.command), int(row("cursor_cmd_7e05dc")), "{name} command");
        assert_eq!(out.state.awake, int(row("win_awake_2b9")) != 0, "{name} awake");
        let time_calls = int(row("time_calls"));
        assert_eq!(out.time_requested, time_calls > 0, "{name} time");
        if time_calls == 0 {
            assert_eq!(out.state.wake_ms as i64, int(row("win_wake_2bc")), "{name} wake");
        }
    }
}
