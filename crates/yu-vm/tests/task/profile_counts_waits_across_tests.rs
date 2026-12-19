use yu_test_support::evidence;

use super::*;

#[test]
fn profile_counts_waits_across_extra_frames_and_resets_at_tick_boundary() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    let evidence = evidence!("render_frame_timing_vectors.flat.tsv");
    let mut s = Scheduler::new();
    s.spawn(seed("a"));
    s.spawn(seed("b"));
    s.node_mut("b").unwrap().deadline_ms = Some(100);
    let mut exec = MockExec::new()
        .script("a", vec![StepOutcome::Yield, StepOutcome::Yield, StepOutcome::Yield])
        .script("b", vec![StepOutcome::Yield])
        .effects("a", vec![Effect::RequestExtraFrame]);
    s.set_pump_profile(true);
    let r = s.tick_frame(&mut exec, 99);
    assert_eq!(
        i64::try_from(r.logical_frames).unwrap(),
        int(get(&evidence, "rerun_flag_0x7e06c0.vm_runs")),
        "two scheduler passes in one frame"
    );
    assert_eq!((r.tasks_stepped, exec.count("a")), (1, 1), "a is not pumped twice");
    let profile = r.profile.unwrap();
    assert_eq!((profile.wait_checks, profile.blocked, profile.bursts), (2, 1, 1));
    let next = s.tick_frame(&mut exec, 100).profile.unwrap();
    assert_eq!((next.wait_checks, next.blocked, next.bursts), (2, 0, 2));
    s.set_pump_profile(false);
    assert!(s.tick_frame(&mut exec, 101).profile.is_none());
}

#[test]
fn frame_wait_decrements_then_wakes() {
    let mut s = Scheduler::new();
    s.spawn(seed("a"));
    s.node_mut("a").unwrap().wait_frames = 2;
    let mut exec = MockExec::new().script("a", vec![StepOutcome::Yield]);
    s.tick_frame(&mut exec, 0);
    assert_eq!(exec.count("a"), 0, "FRAME=2 sleeps the first frame");
    s.tick_frame(&mut exec, 0);
    assert_eq!(exec.count("a"), 1, "wakes on the second frame");
}

#[test]
fn time_deadline_gates_until_due() {
    let mut s = Scheduler::new();
    s.spawn(seed("a"));
    s.node_mut("a").unwrap().deadline_ms = Some(100);
    let mut exec = MockExec::new().script("a", vec![StepOutcome::Yield]);
    s.tick_frame(&mut exec, 99);
    assert_eq!(exec.count("a"), 0);
    s.tick_frame(&mut exec, 100);
    assert_eq!(exec.count("a"), 1);
}

#[test]
fn task_extends_chain_and_new_task_runs_next_logical_frame() {
    let mut s = Scheduler::new();
    s.spawn(seed("a"));
    let mut exec = MockExec::new()
        .script("a", vec![StepOutcome::Yield])
        .effects("a", vec![Effect::RequestExtraFrame, Effect::SpawnTask(seed("b"))]);
    let r = s.tick_frame(&mut exec, 0);
    assert_eq!(r.logical_frames, 2);
    assert_eq!(exec.count("b"), 1);
}

#[test]
fn one_step_per_logical_frame() {
    let mut s = Scheduler::new();
    s.spawn(seed("a"));
    let mut exec = MockExec::new().script("a", vec![StepOutcome::Yield]);
    s.tick_frame(&mut exec, 0);
    s.tick_frame(&mut exec, 0);
    assert_eq!(exec.count("a"), 2);
}

#[test]
fn finished_and_disabled_are_skipped() {
    let mut s = Scheduler::new();
    s.spawn(seed("fin"));
    s.node_mut("fin").unwrap().finished = true;
    s.spawn(seed("dis"));
    s.node_mut("dis").unwrap().enabled = false;
    let mut exec = MockExec::new();
    s.tick_frame(&mut exec, 0);
    assert_eq!(exec.count("fin"), 0);
    assert_eq!(exec.count("dis"), 0);
}

#[test]
fn taskend_effect_unlinks_by_id_immediately() {
    let mut s = Scheduler::new();
    s.spawn(seed("b"));
    s.spawn(seed("a"));
    let mut exec = MockExec::new()
        .script("a", vec![StepOutcome::Yield])
        .effects("a", vec![Effect::FinishTask("b".to_string())]);
    s.tick_frame(&mut exec, 0);
    assert!(
        s.find_by_id("b").is_none(),
        "after TASKEND the task is removed from the chain (EXIST is immediately 0)"
    );
    assert_eq!(exec.count("b"), 0);
}

#[test]
fn taskend_of_self_stops_the_current_pump() {
    let mut s = Scheduler::new();
    s.spawn(seed("a"));
    let mut exec = MockExec::new()
        .script("a", vec![StepOutcome::Continue, StepOutcome::Continue])
        .effects("a", vec![Effect::FinishTask("a".to_string())]);
    s.tick_frame(&mut exec, 0);
    assert_eq!(
        exec.count("a"),
        1,
        "after TASKEND pumping stops immediately; the next command does not run"
    );
}

#[test]
fn same_id_rebuild_starts_at_new_entry_after_taskend() {
    let mut s = Scheduler::new();
    s.spawn(seed("a"));
    s.node_mut("a").unwrap().pc = 99;
    let mut exec = MockExec::new()
        .script("a", vec![StepOutcome::Yield])
        .effects("a", vec![Effect::FinishTask("a".to_string())]);
    s.tick_frame(&mut exec, 0);
    assert!(s.find_by_id("a").is_none());
    let mut again = seed("a");
    again.pc = 7;
    s.spawn(again);
    assert_eq!(s.find_by_id("a").unwrap().pc, 7, "a rebuild does not reuse the old pc");
}

#[test]
fn upsert_reconfigures_in_place() {
    let mut s = Scheduler::new();
    s.spawn(seed("a"));
    {
        let n = s.node_mut("a").unwrap();
        n.wait_frames = 5;
        n.finished = true;
    }
    let mut again = seed("a");
    again.pc = 42;
    s.upsert(again);
    let n = s.find_by_id("a").unwrap();
    assert_eq!(n.pc, 42);
    assert_eq!(n.wait_frames, 0);
    assert!(!n.finished);
}

pub fn strings(value: &str) -> Vec<String> {
    value
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim().trim_matches('"').to_string())
        .collect()
}

#[test]
fn pump_order_is_the_tail_to_head_walk_of_the_ascending_z_list() {
    use yu_test_support::evidence::children;
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::ints;
    let flow = evidence!("flow_sequence_vectors.flat.tsv");
    let sched = evidence!("scheduler_vectors.flat.tsv");

    let mut s = Scheduler::new();
    let mut created = Vec::new();
    for i in children(&flow, "task_z_insertion.created") {
        let base = format!("task_z_insertion.created.{i}");
        let name = get(&flow, &format!("{base}.name")).trim_matches('"');
        let z = get(&flow, &format!("{base}.z"));
        let z = if z == "null" { 1 } else { int(z) };
        created.push((name.to_string(), z));
        s.spawn(seed_z(name, z));
    }
    assert_eq!(
        get(&flow, "task_z_insertion.count").parse::<usize>().unwrap(),
        created.len()
    );
    let list: Vec<i64> = children(&flow, "task_z_insertion.head_to_tail")
        .iter()
        .map(|&i| int(get(&flow, &format!("task_z_insertion.head_to_tail.{i}.z"))))
        .collect();
    let mut ascending: Vec<i64> = created.iter().map(|(_, z)| *z).collect();
    ascending.sort();
    assert_eq!(
        list, ascending,
        "0x457c44 keeps equal-Z nodes in creation order head to tail"
    );
    let pump: Vec<i64> = s.nodes().iter().map(|n| n.priority).collect();
    assert_eq!(
        pump,
        ints(get(&flow, "task_z_insertion.scheduler_pass_order")),
        "the port pumps in tail-to-head order"
    );
    let mut newest_first = created.clone();
    newest_first.reverse();
    newest_first.sort_by_key(|(_, z)| -*z);
    let ids: Vec<String> = newest_first.into_iter().map(|(n, _)| n).collect();
    let pumped: Vec<String> = s.nodes().iter().map(|n| n.id.clone()).collect();
    assert_eq!(pumped, ids, "equal Z: the task created later runs first (U before T)");

    let base_order = strings(get(&sched, "base_order"));
    let mut creation = base_order.clone();
    creation.reverse();
    let mut s = Scheduler::new();
    for name in &creation {
        s.spawn(seed(name));
    }
    let mut exec = MockExec::new();
    for name in &creation {
        exec = exec.script(name, vec![StepOutcome::Yield]);
    }
    s.tick_frame(&mut exec, 0);
    assert_eq!(exec.calls, base_order, "C, B, A: newest first");
}

#[test]
fn flow_sequence_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;
    let sdk = evidence!("flow_sequence_vectors.flat.tsv");
    let game = evidence!("flow_sequence_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("flow_sequence_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "12");
    assert_eq!(
        get(&sdk, "ifend_unmatched.errors"),
        "[\"0x18bb4\"]",
        "IFEND at depth 0 is guarded on 0.474 as well"
    );
    let check = evidence!("sdk_game_address_check.flat.tsv");
    for (twin, cmd) in [
        ("loop", "41"),
        ("loopend", "44"),
        ("loopbreak", "42"),
        ("loopcontinue", "43"),
        ("gosub", "29"),
        ("return", "62"),
        ("go", "28"),
        ("ifend", "34"),
        ("task", "77"),
    ] {
        assert_eq!(
            get(&diff, &format!("twins.{twin}")),
            get(&check, &format!("handlers.{cmd}.game")),
            "{twin}"
        );
    }
}
