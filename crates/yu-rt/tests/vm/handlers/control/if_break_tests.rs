use yu_rt::vm::handlers::control::*;
use yu_rt::vm::{ExecState, IfFrame, LoopFrame};
use yu_test_support::evidence;
fn frame(entry_pc: u32, end_pc: u32, loop_depth: usize) -> IfFrame {
    IfFrame {
        entry_pc,
        end_pc,
        base_a: 0,
        loop_depth,
    }
}

fn loop_frame(if_depth: usize) -> LoopFrame {
    LoopFrame {
        body_pc: 0,
        end_pc: 0,
        limit: -1,
        counter: 1,
        if_depth,
        base_a: 0,
    }
}

#[test]
fn flow_command_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;
    let sdk = evidence!("flow_command_vectors.flat.tsv");
    let game = evidence!("flow_command_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("flow_command_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "21");
    assert_eq!(
        get(
            &sdk,
            "gosub_positional_params_up_to_ten.mixed_ten.int_at_position.10"
        ),
        "2567"
    );
    assert_eq!(
        get(
            &sdk,
            "gosub_positional_params_up_to_ten.strings_then_ints.int_at_position.9"
        ),
        "2311"
    );
    let check = evidence!("sdk_game_address_check.flat.tsv");
    for (twin, cmd) in [
        ("loop", "41"),
        ("ifbreak", "32"),
        ("ifcontinue", "33"),
        ("loopbreak", "42"),
        ("loopcontinue", "43"),
        ("wait", "86"),
        ("go", "28"),
        ("gosub", "29"),
        ("return", "62"),
        ("task", "77"),
    ] {
        assert_eq!(
            get(&diff, &format!("twins.{twin}")),
            get(&check, &format!("handlers.{cmd}.game")),
            "{twin}"
        );
    }
}

#[test]
fn if_break_and_continue_match_0474_flow_vectors() {
    use yu_test_support::evidence::{get, int};
    let evidence = evidence!("flow_command_vectors.flat.tsv");
    let entry = int(get(&evidence, "loop_3.body")) as u32;
    assert_eq!(entry, 257, "the loop body pc of the LOOP vectors (sanity)");
    let scene = || {
        let mut st = ExecState::new(0, 0x100);
        for d in 0..3 {
            st.if_stack.push(if d == 1 {
                frame(0x1111, 0x2222, 5)
            } else {
                frame(0, 0, 0)
            });
        }
        for _ in 0..7 {
            st.loops.push(loop_frame(3));
        }
        st
    };
    for (key, cont) in [("ifbreak_n2", false), ("ifcontinue_n2", true)] {
        let mut st = scene();
        let pc = apply_if_break(&mut st, 2, cont).expect("a jump");
        assert_eq!(
            u64::from(pc),
            int(get(&evidence, &format!("{key}.pc"))) as u64,
            "{key} pc"
        );
        assert_eq!(
            st.if_stack.len(),
            int(get(&evidence, &format!("{key}.if_depth"))) as usize,
            "{key} IF depth"
        );
        assert_eq!(
            st.loops.len(),
            int(get(&evidence, &format!("{key}.loop_depth"))) as usize,
            "{key} loop depth"
        );
        if !cont {
            assert_eq!(st.base_a, 2, "IFBREAK keeps the target frame for its IFEND");
        }
    }
    for (key, cont) in [("ifbreak_n0", false), ("ifcontinue_n0", true)] {
        let mut st = ExecState::new(0, 0x100);
        for _ in 0..3 {
            st.if_stack.push(frame(1, 2, 0));
        }
        assert_eq!(
            apply_if_break(&mut st, 0, cont),
            None,
            "{key}: n = 0 is a no-op"
        );
        assert_eq!(
            st.pc,
            int(get(&evidence, &format!("{key}.pc"))) as u32,
            "{key} pc"
        );
        assert_eq!(
            st.if_stack.len(),
            int(get(&evidence, &format!("{key}.if_depth"))) as usize,
            "{key} IF depth"
        );
        assert_eq!(
            st.loops.len(),
            int(get(&evidence, &format!("{key}.loop_depth"))) as usize,
            "{key} loop depth"
        );
        assert_eq!(
            apply_if_break(&mut st, 4, false),
            None,
            "a level beyond the stack is rejected"
        );
        assert_eq!(st.if_stack.len(), 3);
    }
}

#[test]
fn arg_range_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;
    let sdk = evidence!("p0_arg_range_vectors.flat.tsv");
    let game = evidence!("p0_arg_range_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("p0_arg_range_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "2");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    for (twin, cmd) in [
        ("cg", "1"),
        ("wait", "86"),
        ("dialog", "10"),
        ("sound", "72"),
        ("varact", "84"),
        ("fps", "23"),
        ("font", "21"),
        ("load", "40"),
        ("save", "69"),
        ("mouse", "55"),
        ("window", "87"),
    ] {
        assert_eq!(
            get(&diff, &format!("twins.{twin}")),
            get(&check, &format!("handlers.{cmd}.game")),
            "{twin}"
        );
    }
}

#[test]
fn wait_outcome_matches_the_0474_handler_returns() {
    use yu_test_support::evidence::{get, int};
    let evidence = evidence!("p0_arg_range_vectors.flat.tsv");
    for label in ["WAIT FRAME=0", "WAIT FRAME=3", "WAIT FRAME=2147483647"] {
        let base = format!("commands.{label}");
        let ret = int(get(&evidence, &format!("{base}.ret")));
        let frames: i64 = label
            .rsplit('=')
            .next()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let outcome = wait_outcome(Some(frames), None);
        assert!(
            matches!(outcome, WaitOutcome::Continue) == (ret == 0),
            "{label}: ret {ret:#x} vs {outcome:?}"
        );
        if let WaitOutcome::Frames(n) = outcome {
            assert_eq!(i64::from(n), frames, "{label}: the counter stores FRAME");
        }
    }
    assert_eq!(
        get(&evidence, "commands.WAIT FRAME=-1.errors")
            .trim()
            .trim_matches(['[', ']'])
            .trim_matches('"'),
        "0x18a92",
        "the decoder rejects a negative FRAME"
    );
    assert_eq!(wait_outcome(None, None), WaitOutcome::Continue, "bare WAIT");
    assert_eq!(wait_outcome(Some(0), Some(0)), WaitOutcome::Continue);
    assert_eq!(wait_outcome(None, Some(5)), WaitOutcome::Deadline(5));
    assert_eq!(
        wait_outcome(Some(2), Some(5)),
        WaitOutcome::Frames(2),
        "FRAME wins"
    );
    assert_eq!(
        wait_outcome(Some(0x1_0000_0003), None),
        WaitOutcome::Frames(3),
        "the counter keeps the low 32 bits"
    );
}
