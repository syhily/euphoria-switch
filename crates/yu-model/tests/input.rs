use yu_model::input::*;
use yu_test_support::evidence;
#[test]
fn signed_frame_counter_matches_manual() {
    let mut tl = InputTimeline::new();
    tl.set(0, InputFrame::new(["KEY_Z"]));
    tl.set(2, InputFrame::new(std::iter::empty::<&str>()));
    let mut st = InputState::new();
    st.advance(0, &tl);
    assert_eq!(st.counter("KEY_Z"), 1, "pressed this frame = 1");
    st.advance(1, &tl);
    assert_eq!(st.counter("KEY_Z"), 2, "held = 2");
    st.advance(2, &tl);
    assert_eq!(st.counter("KEY_Z"), -1, "released this frame = -1");
    st.advance(3, &tl);
    assert_eq!(st.counter("KEY_Z"), -2, "keeps decrementing after release");
}

#[test]
fn repress_after_release_restarts_at_one() {
    let mut tl = InputTimeline::new();
    tl.set(0, InputFrame::new(["KEY_Z"]));
    tl.set(1, InputFrame::new(std::iter::empty::<&str>()));
    tl.set(11, InputFrame::new(["KEY_Z"]));
    let mut st = InputState::new();
    for f in 0..=10 {
        st.advance(f, &tl);
    }
    assert_eq!(st.counter("KEY_Z"), -10, "10 frames after release = -10");
    st.advance(11, &tl);
    assert_eq!(
        st.counter("KEY_Z"),
        1,
        "a fresh press restarts counting from 1"
    );
    st.advance(12, &tl);
    assert_eq!(st.counter("KEY_Z"), 2, "still held = 2");
}

#[test]
fn any_counter_positive_while_held() {
    let mut tl = InputTimeline::new();
    tl.set(0, InputFrame::new(["KEY_A", "KEY_B"]));
    let mut st = InputState::new();
    st.advance(0, &tl);
    assert!(st.any_counter() > 0);
}

#[test]
fn timeline_pruning_keeps_current_and_future_frames() {
    let mut timeline = InputTimeline::new();
    timeline.set(1, InputFrame::new(["MOUSE_L"]));
    timeline.set(2, InputFrame::default());
    timeline.set(3, InputFrame::new(["KEY_ENTER"]));
    timeline.prune_before(2);
    assert_eq!(timeline.len(), 2);
    assert!(timeline.at(1).is_none());
    assert!(timeline.at(2).is_some());
    assert!(timeline.at(3).is_some());
}

#[test]
fn text_advance_uses_configured_button_codes() {
    let mut tl = InputTimeline::new();
    tl.set(0, InputFrame::new(["KEY_ENTER"]));
    let mut st = InputState::new();
    st.advance(0, &tl);
    let click = [13, 0x3ff, 0x3ff, 0x3ff];
    let skip = [0x3ff; 4];
    assert!(
        st.text_advance_requested(&click, &skip),
        "ENTER is the click button by default"
    );
    let click = [1, 0x3ff, 0x3ff, 0x3ff];
    assert!(
        !st.text_advance_requested(&click, &skip),
        "after switching to the mouse, ENTER no longer advances"
    );
}

#[test]
fn source_disable_freezes_counters() {
    let mut tl = InputTimeline::new();
    tl.set(0, InputFrame::new(std::iter::empty::<&str>()));
    tl.set(1, InputFrame::new(["KEY_Z"]));
    tl.set(2, InputFrame::new(["KEY_Z"]));
    let mut st = InputState::new();
    st.advance(0, &tl);
    let before = st.counter("KEY_Z");
    st.apply_input(Some(false), None, None);
    st.advance(1, &tl);
    assert_eq!(
        st.counter("KEY_Z"),
        before,
        "counters freeze while KEY is disabled"
    );
    st.apply_input(Some(true), None, None);
    st.advance(2, &tl);
    assert_eq!(
        st.counter("KEY_Z"),
        1,
        "re-enabling produces a press edge from the physical state"
    );
}

#[test]
fn counter_producers_and_writes_match_0474_vectors() {
    use yu_test_support::evidence::{get, int, ints};
    let evidence = evidence!("input_loop_vectors.flat.tsv");
    let base = "let_then_event_increment";
    let mut c = Counter {
        value: 1,
        down: true,
    };
    c.write(ints(get(&evidence, &format!("{base}.after_let")))[0]);
    c.step(true);
    assert_eq!(
        c.value,
        ints(get(&evidence, &format!("{base}.after_producer")))[0]
    );
    assert_eq!(c.value, ints(get(&evidence, &format!("{base}.counter")))[0]);
    assert!(c.down, "state 2 = held");
    assert_eq!(
        get(&evidence, &format!("{base}.producer")).trim_matches('"'),
        "0x4517dc"
    );

    let mut c = Counter {
        value: 7,
        down: true,
    };
    c.step(false);
    assert_eq!(
        vec![c.value, c.value, if c.down { 2 } else { 0 }],
        ints(get(&evidence, "reset_then_decrement.after_reset")),
        "release: counter -1, state 0"
    );
    c.step(false);
    assert_eq!(
        vec![c.value, c.value, if c.down { 2 } else { 0 }],
        ints(get(&evidence, "reset_then_decrement.after_decrement")),
        "idle decrement: -2"
    );
    assert_eq!(
        get(&evidence, "reset_then_decrement.producers").trim(),
        "[\"0x4517f4\",\"0x4517c4\"]"
    );

    let mut c = Counter {
        value: 1,
        down: false,
    };
    c.write(int(get(&evidence, "state0_negative_write.rhs")));
    assert_eq!(
        c.value,
        int(get(&evidence, "state0_negative_write.read_back"))
    );
    let mut c = Counter {
        value: 1,
        down: false,
    };
    c.write(int(get(&evidence, "state0_positive_write_zeroes.rhs")));
    assert_eq!(
        c.value,
        int(get(&evidence, "state0_positive_write_zeroes.read_back"))
    );
    assert_eq!(
        int(get(&evidence, "generic_event_leaves_latches.keylast")),
        127
    );
    assert_eq!(
        int(get(&evidence, "generic_event_leaves_latches.mouselast")),
        127
    );
}

#[test]
fn let_command_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;
    let sdk = evidence!("let_command_vectors.flat.tsv");
    let game = evidence!("let_command_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("let_command_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "14");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(get(&diff, "twins.let"), get(&check, "handlers.39.game"));
}

#[test]
fn input_loop_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;
    let sdk = evidence!("input_loop_vectors.flat.tsv");
    let game = evidence!("input_loop_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("input_loop_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "5");
    assert_eq!(get(&diff, "twins.inc"), "\"0x453014\"");
    assert_eq!(get(&diff, "twins.reset"), "\"0x45302c\"");
    assert_eq!(get(&diff, "twins.dec"), "\"0x452ffc\"");
}

#[test]
fn let_command_vectors_match_0474_stores() {
    use yu_model::value::Value;
    use yu_test_support::evidence::{get, int};
    let evidence = evidence!("let_command_vectors.flat.tsv");
    for (case, state) in [
        ("mouse_l_state2_rhs3", true),
        ("mouse_l_state0_rhs3", false),
        ("mouse_l_state2_rhs0", true),
    ] {
        let base = case.to_string();
        let mut c = Counter {
            value: 1,
            down: state,
        };
        assert_eq!(
            i64::from(state) * 2,
            int(get(&evidence, &format!("{base}.state"))),
            "{case} held state"
        );
        c.write(int(get(&evidence, &format!("{base}.rhs"))));
        assert_eq!(
            c.value,
            int(get(&evidence, &format!("{base}.read_back"))),
            "{case}"
        );
    }
    assert_eq!(
        Value::Float(1.9).to_int_lossy(),
        int(get(&evidence, "menu_float_to_int.read_back"))
    );
    assert_eq!(int(get(&evidence, "menu_int.read_back")), 0x123);
    for slot in [
        "window_min",
        "window_close",
        "window_caption",
        "keylast",
        "mouselast",
    ] {
        assert_eq!(
            int(get(&evidence, &format!("{slot}.read_back"))),
            0,
            "{slot} stores 0 over 127"
        );
    }
    assert_eq!(get(&evidence, "text.read_back").trim_matches('"'), "");
    assert_eq!(int(get(&evidence, "text_flag.length")), 0);
    assert_eq!(int(get(&evidence, "inp_valid_index.read_back")), 2);
    assert_eq!(int(get(&evidence, "inp_zero_index_ignored.read_back")), 7);
}

#[test]
fn script_write_is_clamped_by_physical_state() {
    let mut st = InputState::new();
    st.set_counter("MOUSE_L", 5);
    assert_eq!(
        st.counter("MOUSE_L"),
        0,
        "positive values clear to 0 when not held"
    );
    let mut tl = InputTimeline::new();
    tl.set(0, InputFrame::new(["MOUSE_L"]));
    st.advance(0, &tl);
    st.set_counter("MOUSE_L", 5);
    assert_eq!(
        st.counter("MOUSE_L"),
        5,
        "positive values persist while held"
    );
    st.set_counter("MOUSE_L", 0);
    assert_eq!(st.counter("MOUSE_L"), 0, "writing 0 while held clears");
}

#[test]
fn wheel_pulse_is_one_frame() {
    let mut tl = InputTimeline::new();
    tl.set(
        0,
        InputFrame::new(std::iter::empty::<&str>()).with_pulse("MOUSE_U"),
    );
    tl.set(1, InputFrame::new(std::iter::empty::<&str>()));
    let mut st = InputState::new();
    st.advance(0, &tl);
    assert_eq!(st.counter("MOUSE_U"), 1, "pulse frame = 1");
    st.advance(1, &tl);
    assert_eq!(st.counter("MOUSE_U"), -1, "auto-release the next frame");
}

#[test]
fn last_key_and_mouse_codes_follow_engine() {
    let mut tl = InputTimeline::new();
    tl.set(0, InputFrame::new(std::iter::empty::<&str>()));
    tl.set(1, InputFrame::new(["KEY_A"]));
    tl.set(2, InputFrame::new(std::iter::empty::<&str>()));
    tl.set(3, InputFrame::new(["MOUSE_L"]));
    let mut st = InputState::new();
    for frame in 0..=3 {
        st.advance(frame, &tl);
    }
    assert_eq!(st.keylast(), 65, "_KEYLAST = VK_A");
    assert_eq!(st.mouselast(), 1, "_MOUSELAST = left button code 1");
}

#[test]
fn inp_write_uses_same_clamp_as_named_buttons() {
    let mut st = InputState::new();
    st.set_counter_code(0x5a, 7);
    assert_eq!(
        st.inp(0x5a).unwrap(),
        0,
        "positive write-backs clear to 0 when not held"
    );
    let mut tl = InputTimeline::new();
    tl.set(0, InputFrame::new(["KEY_Z"]));
    st.advance(0, &tl);
    st.set_counter_code(0x5a, 7);
    assert_eq!(
        st.inp(0x5a).unwrap(),
        7,
        "positive values persist while held"
    );
}

#[test]
fn mouse_settings_are_script_visible() {
    let mut st = InputState::new();
    st.apply_mouse(
        Some(1),
        Some(1500),
        Some(1),
        Some(0),
        Some(0),
        Some(11),
        Some(50),
        Some(20),
        Some(8),
        Some(8),
        Some(b"ES.MCURSOR"),
    );
    let s = st.settings();
    assert_eq!(s.mouse_mode, 1);
    assert_eq!(s.mouse_time_ms, 1500);
    assert!(s.move_reactive && !s.click_reactive && !s.wheel_reactive);
    assert_eq!(s.cursor, 11);
    assert_eq!(s.cursor_hotspot, (8, 8));
    assert_eq!(st.cursor(), (50, 20));
    assert_eq!(s.cursor_id, b"ES.MCURSOR");
    assert_eq!(st.take_cursor_warp(), Some((Some(50), Some(20))));
}

#[test]
fn mouse_keyword_vectors_drive_apply_mouse() {
    use yu_test_support::evidence::{get, int, ints};
    let ev = evidence!("p2_mouse_vectors.flat.tsv");
    {
        let d = InputSettings::default();
        let row = |key: &str| get(&ev, &format!("initial_state.{key}"));
        assert_eq!(i64::from(d.mouse_mode), int(row("mode_596760")));
        assert_eq!(d.mouse_mode == 1, int(row("autohide_596764")) != 0);
        assert_eq!(d.mouse_time_ms as u32, int(row("time_596768")) as u32);
    }
    for label in ["cursor_hidden", "cursor_shown"] {
        let base = format!("keyword_groups.click_mode_time_wheel_{label}");
        let row = |key: &str| get(&ev, &format!("{base}.{key}"));
        assert_eq!(row("ret"), "0");
        assert_eq!(row("errors"), "[]");
        assert_eq!(row("counter_reads"), "[]");
        let mut st = InputState::new();
        st.settings_mut().mouse_mode = 1;
        st.apply_mouse(
            Some(1),
            Some(2500),
            Some(0),
            Some(0),
            Some(0),
            None,
            None,
            None,
            None,
            None,
            None,
        );
        let s = st.settings();
        assert_eq!(i64::from(s.mouse_mode), int(row("mode_596760")));
        assert_eq!(s.mouse_mode == 1, int(row("autohide_596764")) != 0);
        assert_eq!(s.mouse_time_ms as u32, int(row("time_596768")) as u32);
        assert_eq!(s.move_reactive, int(row("win_move_2b6")) != 0, "{base}");
        assert_eq!(s.click_reactive, int(row("win_click_2b7")) != 0, "{base}");
        assert_eq!(s.wheel_reactive, int(row("win_wheel_2b8")) != 0, "{base}");
    }
    for (index, id, expected) in [
        (0i64, 0x7f00i64, 0i64),
        (1, 0x7f01, 1),
        (2, 0x7f02, 2),
        (3, 0x7f03, 3),
        (4, 0x7f04, 4),
        (5, 0x7f82, 5),
        (6, 0x7f83, 6),
        (7, 0x7f84, 7),
        (8, 0x7f85, 8),
        (9, 0x7f86, 9),
        (10, 0x7f88, 10),
        (11, 0x7f89, 11),
        (12, 0x7f8a, 12),
        (13, 0x7f8b, 13),
        (14, 0x7f00, 0),
        (-1, 0x7f00, 0),
    ] {
        let base = format!("keyword_groups.cursor_{index}");
        let calls = get(&ev, &format!("{base}.calls"));
        let needle = "\"LoadCursorA\",0,";
        let rest = &calls[calls.find(needle).expect("LoadCursorA") + needle.len()..];
        let end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        let loaded: i64 = rest[..end].parse().expect("cursor id");
        assert_eq!(loaded, id, "{base}");
        let mut st = InputState::new();
        st.apply_mouse(
            None,
            None,
            None,
            None,
            None,
            Some(index),
            None,
            None,
            None,
            None,
            None,
        );
        assert_eq!(st.settings().cursor, expected, "{base}");
    }
    for value in [0i64, 1, 2, 3, -1, 0x1_0000_0000] {
        for state in [
            "cursor_hidden",
            "cursor_shown",
            "shown_awake",
            "hidden_awake",
        ] {
            let base = format!("mode_time_flags.mode_{value}_{state}");
            let mut st = InputState::new();
            st.settings_mut().mouse_mode = 1;
            st.apply_mouse(
                Some(value),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
            );
            assert_eq!(
                i64::from(st.settings().mouse_mode),
                int(get(&ev, &format!("{base}.mode_596760"))),
                "{base}"
            );
            assert_eq!(
                st.settings().mouse_mode == 1,
                int(get(&ev, &format!("{base}.autohide_596764"))) != 0,
                "{base}"
            );
        }
    }
    for value in [2500i64, 0, -1, -2000, 0x1_0000_0005] {
        let base = format!("mode_time_flags.time_{value}");
        let recorded = int(get(&ev, &format!("{base}.time_596768")));
        let mut st = InputState::new();
        st.apply_mouse(
            None,
            Some(value),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        );
        assert_eq!(
            st.settings().mouse_time_ms as u32,
            recorded as u32,
            "{base}"
        );
        assert_eq!(
            st.settings().mouse_time_ms,
            i64::from(recorded as i32),
            "{base}"
        );
    }
    for (name, field) in [
        ("move", "win_move_2b6"),
        ("click", "win_click_2b7"),
        ("wheel", "win_wheel_2b8"),
    ] {
        for value in [1i64, 0, 256, -1, 0x100] {
            let base = format!("mode_time_flags.{name}_{value}");
            let byte = int(get(&ev, &format!("{base}.{field}")));
            assert_eq!(byte, i64::from(value as u8), "{base} stored byte");
            let (m, c, w) = match name {
                "move" => (Some(value), None, None),
                "click" => (None, Some(value), None),
                _ => (None, None, Some(value)),
            };
            let mut st = InputState::new();
            st.apply_mouse(None, None, m, c, w, None, None, None, None, None, None);
            let s = st.settings();
            let flag = match name {
                "move" => s.move_reactive,
                "click" => s.click_reactive,
                _ => s.wheel_reactive,
            };
            assert_eq!(flag, byte != 0, "{base}");
        }
    }
    {
        let base = "warp.x_y";
        let mut st = InputState::new();
        st.apply_mouse(
            None,
            None,
            None,
            None,
            None,
            None,
            Some(100),
            Some(200),
            None,
            None,
            None,
        );
        assert_eq!(
            st.cursor(),
            (
                int(get(&ev, &format!("{base}.win_x_2ac"))),
                int(get(&ev, &format!("{base}.win_y_2b0")))
            )
        );
        assert!(get(&ev, &format!("{base}.calls")).contains("[\"SetCursorPos\",110,400]"));
        assert_eq!(st.take_cursor_warp(), Some((Some(100), Some(200))));
        assert_eq!(st.take_cursor_warp(), None);
    }
    {
        let base = "warp.x_only_keeps_y";
        let mut st = InputState::new();
        st.set_cursor(7, 9);
        st.apply_mouse(
            None,
            None,
            None,
            None,
            None,
            None,
            Some(100),
            None,
            None,
            None,
            None,
        );
        assert_eq!(
            st.cursor(),
            (
                int(get(&ev, &format!("{base}.win_x_2ac"))),
                int(get(&ev, &format!("{base}.win_y_2b0")))
            )
        );
        assert_eq!(st.take_cursor_warp(), Some((Some(100), None)));
    }
    for (case, hx, hy) in [
        ("id_with_asset_hx_8_hy_8", 8i64, 8i64),
        ("id_with_asset_hx_0x12345_hy_neg1", 0x12345, -1),
    ] {
        let base = format!("custom_cursor.{case}");
        let icon = ints(get(&ev, &format!("{base}.iconinfo")));
        let mut st = InputState::new();
        st.apply_mouse(
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Some(hx),
            Some(hy),
            Some(b"ES.MCURSOR"),
        );
        assert_eq!(icon[0], 0, "{base} fIcon");
        assert_eq!(st.settings().cursor_hotspot, (icon[1], icon[2]), "{base}");
        assert_eq!(st.settings().cursor_id, b"ES.MCURSOR", "{base}");
    }
    {
        let base = "keyword_groups.hx_hy_id_without_asset_list";
        let mut st = InputState::new();
        st.apply_mouse(
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Some(8),
            Some(8),
            Some(b"ES.MCURSOR"),
        );
        assert_eq!(get(&ev, &format!("{base}.ret")), "0");
        assert_eq!(get(&ev, &format!("{base}.calls")), "[]");
        assert_eq!(st.settings().cursor_hotspot, (8, 8));
        assert_eq!(st.settings().cursor_id, b"ES.MCURSOR");
    }
}

#[test]
fn mouse_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;
    let sdk = evidence!("p2_mouse_vectors.flat.tsv");
    let game = evidence!("p2_mouse_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("p2_mouse_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "6");
    assert_eq!(get(&diff, "twins.mouse"), "\"0x4440a4\"");
    assert_eq!(get(&diff, "twins.frame_loop"), "\"0x41260a\"");
    assert_eq!(get(&diff, "twins.show_cursor"), "\"0x439310\"");
    assert_eq!(get(&diff, "twins.cursor_builder"), "\"0x4446d0\"");
}
