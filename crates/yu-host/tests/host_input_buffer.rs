#![allow(clippy::unwrap_used)]

use yu_engine::engine::Engine;
use yu_engine::engine::EngineOptions;
use yu_host::input::HostInputBuffer;

fn fixture_engine(tag: &str) -> Engine {
    let root = std::env::temp_dir().join(format!("yu-input-buf-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    yu_test_support::synthetic::write_engine_fixture(&root).unwrap();
    let project = yu_engine::project::Project::discover(&root, None).unwrap();
    let mut opts = EngineOptions {
        render: false,
        warm_text: false,
        ..EngineOptions::default()
    };
    opts.tuning.prefetch = false;
    let tuning = opts.tuning;
    Engine::with_renderer(project, opts, move |store| {
        yu_test_support::soft::SoftRenderer::new_with_tuning(store, tuning)
    })
    .unwrap()
}

#[test]
fn press_and_release_in_one_batch_registers_click() {
    let mut e = fixture_engine("quick-click");
    for _ in 0..5 {
        e.tick().unwrap();
    }
    let mut buf = HostInputBuffer::new((0, 0));

    buf.update_key_state("MOUSE_L", true);
    buf.update_key_state("MOUSE_L", false);
    buf.flush(&mut e);

    assert!(!buf.key_states.get("MOUSE_L").copied().unwrap_or(false));
    e.tick().unwrap();
    assert_eq!(
        e.input_counter(1).unwrap_or(0),
        1,
        "a click whose press and release both arrived before flush must still register"
    );

    e.tick().unwrap();
    assert!(
        e.input_counter(1).unwrap_or(0) < 0,
        "the deferred release must still release after one frame"
    );
}

#[test]
fn keyboard_press_and_release_in_one_batch_registers() {
    let mut e = fixture_engine("quick-key");
    for _ in 0..5 {
        e.tick().unwrap();
    }
    let mut buf = HostInputBuffer::new((0, 0));

    buf.press_key_filtered("KEY_ENTER", true, false);
    buf.press_key_filtered("KEY_ENTER", false, false);
    buf.flush(&mut e);

    e.tick().unwrap();
    assert_eq!(
        e.input_counter(13).unwrap_or(0),
        1,
        "a quick key tap inside one host frame must not be swallowed"
    );
}

#[test]
fn two_clicks_across_batches_before_tick_are_not_lost() {
    let mut e = fixture_engine("two-batches");
    for _ in 0..5 {
        e.tick().unwrap();
    }
    let mut buf = HostInputBuffer::new((0, 0));

    buf.update_key_state("MOUSE_L", true);
    buf.flush(&mut e);
    buf.update_key_state("MOUSE_L", false);
    buf.flush(&mut e);

    e.tick().unwrap();
    assert_eq!(e.input_counter(1).unwrap_or(0), 1);
}

#[test]
fn release_all_held_clears_pending_and_releases_engine() {
    let mut e = fixture_engine("release-all");
    for _ in 0..5 {
        e.tick().unwrap();
    }
    let mut buf = HostInputBuffer::new((0, 0));

    buf.update_key_state("MOUSE_L", true);
    buf.update_key_state("KEY_SPACE", true);
    buf.flush(&mut e);
    e.tick().unwrap();
    assert_eq!(e.input_counter(1).unwrap_or(0), 1);
    assert_eq!(e.input_counter(32).unwrap_or(0), 1);

    buf.release_all_held(&mut e);
    assert!(!buf.key_states.get("MOUSE_L").copied().unwrap_or(false));
    assert!(!buf.key_states.get("KEY_SPACE").copied().unwrap_or(false));
    buf.flush(&mut e);
    e.tick().unwrap();
    assert!(e.input_counter(1).unwrap_or(0) < 0);
    assert!(e.input_counter(32).unwrap_or(0) < 0);
}

#[test]
fn cursor_position_updates_on_flush() {
    let mut e = fixture_engine("cursor");
    let mut buf = HostInputBuffer::new((10, 10));
    buf.set_cursor((300, 200));
    buf.flush(&mut e);
    assert_eq!(e.cursor(), (300, 200));
}

#[test]
fn press_then_release_all_in_same_batch_keeps_click_edge() {
    let mut e = fixture_engine("press-then-release-all");
    for _ in 0..5 {
        e.tick().unwrap();
    }
    let mut buf = HostInputBuffer::new((0, 0));

    buf.update_key_state("MOUSE_L", true);
    buf.release_all_held(&mut e);
    buf.flush(&mut e);

    e.tick().unwrap();
    assert_eq!(
        e.input_counter(1).unwrap_or(0),
        1,
        "a mouse press that arrived before a focus release in the same batch must not be dropped"
    );
    assert!(!buf.key_states.get("MOUSE_L").copied().unwrap_or(false));

    e.tick().unwrap();
    assert!(
        e.input_counter(1).unwrap_or(0) < 0,
        "focus release still releases the button"
    );
}

#[test]
fn release_and_repress_between_ticks_produces_fresh_press_edge() {
    let mut e = fixture_engine("release-repress");
    for _ in 0..5 {
        e.tick().unwrap();
    }
    // Use MOUSE_L code 1 (key_code_abi MOUSE_L = 1). Track counter 1 value: rising edge resets to 1, held goes 2, 3...
    e.set_input("MOUSE_L", true);
    e.tick().unwrap();
    e.tick().unwrap();
    let c_held = e.input_counter(1).unwrap_or(0);
    assert!(c_held >= 2, "held for 2 frames counter >= 2, got {c_held}");

    // Release and press again before next tick (fast double tap within one 16ms frame)
    e.set_input("MOUSE_L", false);
    e.set_input("MOUSE_L", true);
    e.tick().unwrap();
    let c_second = e.input_counter(1).unwrap_or(0);
    println!("c_held={c_held} -> after release+repress in one frame c_second={c_second}");
    assert_eq!(
        c_second, 1,
        "release and re-press between ticks must produce a fresh press (counter=1), not continue holding"
    );
}

#[test]
fn realistic_cadence_clicks_are_not_dropped_by_host_buffer() {
    use std::time::Duration;
    use std::time::Instant;

    for use_buffer in [true, false] {
        let mut e = fixture_engine(if use_buffer { "cadence-buf" } else { "cadence-direct" });
        let t0 = Instant::now();
        e.reset_realtime_clock();
        let mut clock = t0;
        for _ in 0..5 {
            clock += Duration::from_micros(16_666);
            e.tick_realtime_at(clock).unwrap();
        }

        let mut buf = HostInputBuffer::new((0, 0));
        let count_start = e.input_count("MOUSE_L").unwrap_or(0);
        let mut seed = 0x1234_5678u64;
        let mut next_rand = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 32) as u32
        };

        for _ in 0..40 {
            // Mix very fast taps (single host poll) with longer holds (25..150 ms)
            let fast_tap = next_rand() % 4 == 0;
            let set_state = |e: &mut Engine, buf: &mut HostInputBuffer, down: bool| {
                if use_buffer {
                    buf.update_key_state("MOUSE_L", down);
                    buf.flush(e);
                } else {
                    e.set_input("MOUSE_L", down);
                }
            };

            set_state(&mut e, &mut buf, true);
            if fast_tap {
                set_state(&mut e, &mut buf, false);
                clock += Duration::from_micros(16_666);
                e.tick_realtime_at(clock).unwrap();
            } else {
                let hold_ms = 25 + (next_rand() % 125);
                let mut elapsed_ms = 0u32;
                while elapsed_ms < hold_ms {
                    clock += Duration::from_micros(16_666);
                    e.tick_realtime_at(clock).unwrap();
                    elapsed_ms += 16;
                }
                set_state(&mut e, &mut buf, false);
                clock += Duration::from_micros(16_666);
                e.tick_realtime_at(clock).unwrap();
            }

            // Gap of 90..180ms between clicks (allows > double-click window for some)
            let gap_ms = 90 + (next_rand() % 90);
            for _ in 0..(gap_ms / 16).max(1) {
                clock += Duration::from_micros(16_666);
                e.tick_realtime_at(clock).unwrap();
            }
        }

        let clicks = e.input_count("MOUSE_L").unwrap_or(0) - count_start;
        assert_eq!(
            clicks, 40,
            "use_buffer={use_buffer}: all 40 clicks must register a rising edge, got {clicks}"
        );
    }
}
