use yu_model::input::Counter;
use yu_model::input::InputFrame;
use yu_model::input::InputState;
use yu_model::input::InputTimeline;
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
    assert_eq!(st.counter("KEY_Z"), 1, "a fresh press restarts counting from 1");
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
    assert_eq!(st.counter("KEY_Z"), before, "counters freeze while KEY is disabled");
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
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::ints;

    let evidence = evidence!("input_loop_vectors.flat.tsv");
    let base = "let_then_event_increment";
    let mut c = Counter { value: 1, down: true };
    c.write(ints(get(&evidence, &format!("{base}.after_let")))[0]);
    c.step(true);
    assert_eq!(c.value, ints(get(&evidence, &format!("{base}.after_producer")))[0]);
    assert_eq!(c.value, ints(get(&evidence, &format!("{base}.counter")))[0]);
    assert!(c.down, "state 2 = held");
    assert_eq!(
        get(&evidence, &format!("{base}.producer")).trim_matches('"'),
        "0x4517dc"
    );

    let mut c = Counter { value: 7, down: true };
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

    let mut c = Counter { value: 1, down: false };
    c.write(int(get(&evidence, "state0_negative_write.rhs")));
    assert_eq!(c.value, int(get(&evidence, "state0_negative_write.read_back")));
    let mut c = Counter { value: 1, down: false };
    c.write(int(get(&evidence, "state0_positive_write_zeroes.rhs")));
    assert_eq!(c.value, int(get(&evidence, "state0_positive_write_zeroes.read_back")));
    assert_eq!(int(get(&evidence, "generic_event_leaves_latches.keylast")), 127);
    assert_eq!(int(get(&evidence, "generic_event_leaves_latches.mouselast")), 127);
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
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;

    let evidence = evidence!("let_command_vectors.flat.tsv");
    for (case, state) in [
        ("mouse_l_state2_rhs3", true),
        ("mouse_l_state0_rhs3", false),
        ("mouse_l_state2_rhs0", true),
    ] {
        let base = case.to_string();
        let mut c = Counter { value: 1, down: state };
        assert_eq!(
            i64::from(state) * 2,
            int(get(&evidence, &format!("{base}.state"))),
            "{case} held state"
        );
        c.write(int(get(&evidence, &format!("{base}.rhs"))));
        assert_eq!(c.value, int(get(&evidence, &format!("{base}.read_back"))), "{case}");
    }
    assert_eq!(
        Value::Float(1.9).to_int_lossy(),
        int(get(&evidence, "menu_float_to_int.read_back"))
    );
    assert_eq!(int(get(&evidence, "menu_int.read_back")), 0x123);
    for slot in ["window_min", "window_close", "window_caption", "keylast", "mouselast"] {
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
    assert_eq!(st.counter("MOUSE_L"), 0, "positive values clear to 0 when not held");
    let mut tl = InputTimeline::new();
    tl.set(0, InputFrame::new(["MOUSE_L"]));
    st.advance(0, &tl);
    st.set_counter("MOUSE_L", 5);
    assert_eq!(st.counter("MOUSE_L"), 5, "positive values persist while held");
    st.set_counter("MOUSE_L", 0);
    assert_eq!(st.counter("MOUSE_L"), 0, "writing 0 while held clears");
}
