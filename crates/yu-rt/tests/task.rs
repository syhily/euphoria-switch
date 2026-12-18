use std::collections::{HashMap, VecDeque};
use yu_rt::task::*;
use yu_test_support::{evidence, repo_str};

struct MockExec {
    scripts: HashMap<String, VecDeque<StepOutcome>>,
    effects_on_first: HashMap<String, Vec<Effect>>,
    first_seen: HashMap<String, usize>,
    calls: Vec<String>,

    view: Vec<TaskView>,

    unfinished_at_call: Vec<(String, Vec<String>)>,

    fail_once: HashMap<String, String>,
}

impl MockExec {
    fn new() -> Self {
        Self {
            scripts: HashMap::new(),
            effects_on_first: HashMap::new(),
            first_seen: HashMap::new(),
            calls: Vec::new(),
            view: Vec::new(),
            unfinished_at_call: Vec::new(),
            fail_once: HashMap::new(),
        }
    }
    fn script(mut self, id: &str, outs: Vec<StepOutcome>) -> Self {
        self.scripts.insert(id.to_string(), outs.into());
        self
    }
    fn effects(mut self, id: &str, e: Vec<Effect>) -> Self {
        self.effects_on_first.insert(id.to_string(), e);
        self
    }
    fn fail_once(mut self, id: &str, msg: &str) -> Self {
        self.fail_once.insert(id.to_string(), msg.to_string());
        self
    }
    fn count(&self, id: &str) -> usize {
        self.calls.iter().filter(|c| c.as_str() == id).count()
    }
}

impl TaskExecutor for MockExec {
    fn step_command(&mut self, task: &mut TaskNode) -> Result<StepOutcome, String> {
        self.calls.push(task.id.clone());
        let unfinished = self
            .view
            .iter()
            .filter(|v| !v.finished)
            .map(|v| v.id.clone())
            .collect();
        self.unfinished_at_call.push((task.id.clone(), unfinished));
        task.pc += 1;
        if let Some(msg) = self.fail_once.remove(&task.id) {
            return Err(msg);
        }
        Ok(self
            .scripts
            .get_mut(&task.id)
            .and_then(|q| q.pop_front())
            .unwrap_or(StepOutcome::Yield))
    }
    fn sync_task_view(&mut self, view: Vec<TaskView>) {
        self.view = view;
    }
    fn drain_effects(&mut self) -> Vec<Effect> {
        let Some(id) = self.calls.last().cloned() else {
            return Vec::new();
        };
        let n = self.first_seen.entry(id.clone()).or_insert(0);
        *n += 1;
        if *n == 1 {
            self.effects_on_first.remove(&id).unwrap_or_default()
        } else {
            Vec::new()
        }
    }
    fn task_removed(&mut self, _id: &str) {}
}

fn seed(id: &str) -> TaskSeed {
    TaskSeed {
        id: id.to_string(),
        script_id: 0,
        pc: 0,
        enabled: true,
        active: true,
        priority: 1,
        main: false,
    }
}

fn seed_z(id: &str, priority: i64) -> TaskSeed {
    TaskSeed {
        priority,
        ..seed(id)
    }
}

#[test]
fn profile_counts_waits_across_extra_frames_and_resets_at_tick_boundary() {
    use yu_test_support::evidence::{get, int};
    let evidence = evidence!("render_frame_timing_vectors.flat.tsv");
    let mut s = Scheduler::new();
    s.spawn(seed("a"));
    s.spawn(seed("b"));
    s.node_mut("b").unwrap().deadline_ms = Some(100);
    let mut exec = MockExec::new()
        .script(
            "a",
            vec![StepOutcome::Yield, StepOutcome::Yield, StepOutcome::Yield],
        )
        .script("b", vec![StepOutcome::Yield])
        .effects("a", vec![Effect::RequestExtraFrame]);
    s.set_pump_profile(true);
    let r = s.tick_frame(&mut exec, 99);
    assert_eq!(
        i64::try_from(r.logical_frames).unwrap(),
        int(get(&evidence, "rerun_flag_0x7e06c0.vm_runs")),
        "two scheduler passes in one frame"
    );
    assert_eq!(
        (r.tasks_stepped, exec.count("a")),
        (1, 1),
        "a is not pumped twice"
    );
    let profile = r.profile.unwrap();
    assert_eq!(
        (profile.wait_checks, profile.blocked, profile.bursts),
        (2, 1, 1)
    );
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
        .effects(
            "a",
            vec![Effect::RequestExtraFrame, Effect::SpawnTask(seed("b"))],
        );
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
    assert_eq!(
        s.find_by_id("a").unwrap().pc,
        7,
        "a rebuild does not reuse the old pc"
    );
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

fn strings(value: &str) -> Vec<String> {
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
    use yu_test_support::evidence::{children, get, int, ints};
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
        get(&flow, "task_z_insertion.count")
            .parse::<usize>()
            .unwrap(),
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
    assert_eq!(
        pumped, ids,
        "equal Z: the task created later runs first (U before T)"
    );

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

#[test]
fn scheduler_vectors_match_0474_pass_gates() {
    use yu_test_support::evidence::{get, int, ints};
    for sched in [
        evidence!("scheduler_vectors.flat.tsv"),
        evidence!("scheduler_vectors_game.flat.tsv"),
    ] {
        let strings = |path: &str| strings(get(&sched, path));
        let three = |s: &mut Scheduler| {
            for name in ["A", "B", "C"] {
                s.spawn(seed(name));
            }
        };

        let mut s = Scheduler::new();
        three(&mut s);
        let mut exec = MockExec::new();
        for name in ["A", "B", "C"] {
            exec = exec.script(name, vec![StepOutcome::Yield; 4]);
        }
        let mut seen = Vec::new();
        let mut after = Vec::new();
        for i in 0..3 {
            let base = format!("wait_frames.frames.{i}");
            s.node_mut("B").unwrap().wait_frames =
                int(get(&sched, &format!("{base}.wait_before"))) as u32;
            exec.calls.clear();
            s.tick_frame(&mut exec, 0);
            seen.push(exec.calls.clone());
            after.push(i64::from(s.node_mut("B").unwrap().wait_frames));
        }
        let expected: Vec<Vec<String>> = (0..3)
            .map(|i| strings(&format!("wait_frames.frames.{i}.order")))
            .collect();
        assert_eq!(seen, expected);
        assert_eq!(
            after,
            (0..3)
                .map(|i| int(get(&sched, &format!("wait_frames.frames.{i}.wait_after"))))
                .collect::<Vec<_>>(),
            "the counter is decremented once per pass"
        );

        struct ClickWait(MockExec);
        impl TaskExecutor for ClickWait {
            fn step_command(&mut self, task: &mut TaskNode) -> Result<StepOutcome, String> {
                self.0.step_command(task)
            }
            fn sync_task_view(&mut self, view: Vec<TaskView>) {
                self.0.sync_task_view(view)
            }
            fn text_auto_mode(&self) -> bool {
                true
            }
            fn text_reveal_complete(&self) -> bool {
                false
            }
        }
        let mut s = Scheduler::new();
        three(&mut s);
        s.node_mut("B").unwrap().text_rest = true;
        let mut exec = ClickWait(MockExec::new());
        s.tick_frame(&mut exec, 0);
        assert_eq!(exec.0.calls, strings("click_wait.order"));
        assert!(
            s.node_mut("B").unwrap().text_rest,
            "the click-wait flag stays set until the text engine clears it"
        );
        assert_eq!(
            get(&sched, "click_wait.waiting_task_remains_current"),
            "false",
            "after the pass the current-task global no longer points at B"
        );

        let mut s = Scheduler::new();
        three(&mut s);
        let stamp = s.frame() + 1;
        s.node_mut("B").unwrap().last_frame = stamp;
        let mut exec = MockExec::new();
        s.tick_frame(&mut exec, 0);
        assert_eq!(exec.calls, strings("frame_timestamp_skip.order"));
        assert_eq!(
            get(&sched, "frame_timestamp_skip.skipped").trim_matches('"'),
            "B"
        );
        assert_eq!(
            ints(get(&sched, "frame_timestamp_skip.global_timestamp")),
            vec![2, 0]
        );

        let mut s = Scheduler::new();
        three(&mut s);
        assert!(s.finish_by_id("B"));
        let remaining: Vec<String> = s.nodes().iter().map(|n| n.id.clone()).collect();
        let mut head_to_tail = remaining.clone();
        head_to_tail.reverse();
        assert_eq!(
            head_to_tail,
            vec!["A".to_string(), "C".to_string()],
            "0x449f14: head A, then C"
        );
        assert_eq!(s.nodes().len(), 2, "manager count 2");

        let mut s = Scheduler::new();
        three(&mut s);
        s.spawn(seed_z("D", 0));
        let mut exec = MockExec::new();
        s.tick_frame(&mut exec, 0);
        assert_eq!(exec.calls, strings("new_task_first_run.order"));
        assert_eq!(
            get(&sched, "new_task_first_run.first_run").trim_matches('"'),
            "end of the current scheduler pass after older tasks"
        );
    }
    let diff = evidence!("scheduler_vectors_game_diff.flat.tsv");
    for case in [
        "base_order",
        "wait_frames",
        "click_wait",
        "frame_timestamp_skip",
        "taskend_unlink",
        "new_task_first_run",
    ] {
        assert_eq!(get(&diff, &format!("{case}.identical")), "true", "{case}");
    }
    assert_eq!(get(&diff, "identical_cases"), "6");
}

#[test]
fn vm_task_loop_vectors_match_port_let_wait_and_pump_order() {
    use yu_test_support::evidence::{get, int, ints};
    let sdk = evidence!("vm_task_loop_vectors.flat.tsv");
    let game = evidence!("vm_task_loop_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("vm_task_loop_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "23");
    assert_eq!(
        int(get(
            &sdk,
            "fileinfo_filesystem_sequence.frames.0.tasks.A.vars.1001"
        )),
        0
    );
    assert_eq!(
        int(get(
            &sdk,
            "fileinfo_filesystem_sequence.frames.0.tasks.A.vars.1002"
        )),
        1
    );
    assert_eq!(
        int(get(
            &sdk,
            "fileinfo_filesystem_sequence.frames.0.tasks.A.vars.1003"
        )),
        1
    );
    assert_eq!(
        get(&sdk, "fileinfo_filesystem_sequence.vfs_lookups.2.exists"),
        "true"
    );
    assert_eq!(
        get(&sdk, "fileinfo_filesystem_sequence.vfs_lookups.0.exists"),
        "false"
    );
    assert_eq!(
        get(&sdk, "fileinfo_filesystem_sequence.vfs_lookups.1.exists"),
        "true"
    );
    assert_eq!(
        int(get(&sdk, "scheduler_rerun.frames.0.scheduler_passes")),
        2
    );
    assert_eq!(
        int(get(&sdk, "scheduler_rerun.frames.0.tasks.A.vars.1001")),
        7
    );
    assert_eq!(int(get(&sdk, "ysv_string_initializers.declarations")), 2662);
    assert_eq!(get(&sdk, "ysv_string_initializers.init_eval_errors"), "[]");
    assert_eq!(
        int(get(&sdk, "let_sequence.frames.0.tasks.A.vars.1001")),
        30
    );
    assert_eq!(
        int(get(
            &sdk,
            "timestamp_skip_sequence.frames.0.tasks.A.vars.1001"
        )),
        0
    );
    assert_eq!(
        int(get(
            &sdk,
            "timestamp_skip_sequence.frames.1.tasks.A.vars.1001"
        )),
        5
    );
    assert_eq!(
        int(get(
            &sdk,
            "wait_frame_time_precedence.frames.0.tasks.A.wait_frames"
        )),
        2
    );
    assert_eq!(
        int(get(
            &sdk,
            "wait_frame_time_precedence.frames.0.tasks.A.wait_deadline"
        )),
        0
    );
    assert_eq!(
        int(get(
            &sdk,
            "wait_frame_time_precedence.frames.2.tasks.A.vars.1001"
        )),
        7
    );
    assert_eq!(
        int(get(
            &sdk,
            "text_click_wait_sequence.frames.0.tasks.A.vars.1001"
        )),
        0
    );
    assert_eq!(
        int(get(
            &sdk,
            "text_click_wait_sequence.frames.1.tasks.A.vars.1001"
        )),
        5
    );
    assert_eq!(
        int(get(&sdk, "long_burst_sequence.frames.0.tasks.A.pc")),
        1100
    );
    assert_eq!(
        int(get(&sdk, "long_burst_sequence.frames.0.sentinel.0.pc")),
        1100
    );
    assert_eq!(
        int(get(
            &sdk,
            "per_command_state_sequence.frames.0.commands.0.pc"
        )),
        1
    );
    assert_eq!(
        int(get(
            &sdk,
            "per_command_state_sequence.frames.0.commands.0.frame_ts"
        )),
        0
    );
    assert_eq!(
        int(get(
            &sdk,
            "per_command_state_sequence.frames.0.commands.0.clock"
        )),
        0
    );
    assert_eq!(
        get(
            &sdk,
            "per_command_state_sequence.frames.0.commands.0.task_order"
        ),
        "[\"A\"]"
    );
    assert_eq!(
        int(get(
            &sdk,
            "per_command_state_sequence.frames.0.commands.1.wait_frames"
        )),
        2
    );
    assert_eq!(
        int(get(
            &sdk,
            "per_command_state_sequence.frames.2.commands.0.vars.1001"
        )),
        5
    );
    assert_eq!(
        int(get(
            &sdk,
            "per_command_state_sequence.frames.2.commands.1.vars.1001"
        )),
        6
    );
    assert_eq!(
        int(get(&sdk, "cursor_edge_poll_sequence.top_left.edge_flags")),
        1
    );
    assert_eq!(
        int(get(
            &sdk,
            "cursor_edge_poll_sequence.bottom_right.edge_flags"
        )),
        8
    );
    assert_eq!(
        int(get(&sdk, "cursor_edge_poll_sequence.interior.edge_flags")),
        0
    );
    assert_eq!(
        int(get(&sdk, "end_command_sequence.frames.0.tasks.A.vars.1001")),
        3
    );
    assert_eq!(
        int(get(&sdk, "end_command_sequence.frames.0.tasks.B.vars.1002")),
        0
    );
    assert_eq!(
        int(get(&sdk, "end_command_sequence.frames.1.tasks.B.vars.1002")),
        9
    );
    assert_eq!(
        int(get(
            &sdk,
            "multi_task_timer_wait_sequence.frames.0.tasks.A.wait_deadline"
        )),
        1005
    );
    assert_eq!(
        get(
            &sdk,
            "multi_task_timer_wait_sequence.frames.0.commands.0.task_order"
        ),
        "[\"B\",\"A\"]"
    );
    assert_eq!(
        int(get(
            &sdk,
            "multi_task_timer_wait_sequence.frames.2.tasks.A.vars.1001"
        )),
        9
    );
    assert_eq!(
        int(get(
            &sdk,
            "loop_control_sequence.frames.0.tasks.A.vars.1001"
        )),
        3
    );
    assert_eq!(
        int(get(&sdk, "loop_control_sequence.frames.0.tasks.A.pc")),
        3
    );
    assert_eq!(
        int(get(
            &sdk,
            "wait_frame_sequence.frames.0.tasks.A.wait_frames"
        )),
        2
    );
    assert_eq!(
        int(get(&sdk, "wait_frame_sequence.frames.0.tasks.A.vars.1001")),
        5
    );
    assert_eq!(
        int(get(
            &sdk,
            "wait_frame_sequence.frames.1.tasks.A.wait_frames"
        )),
        1
    );
    assert_eq!(
        int(get(&sdk, "wait_frame_sequence.frames.2.tasks.A.vars.1001")),
        12
    );
    assert_eq!(
        int(get(
            &sdk,
            "wait_time_sequence.frames.0.tasks.A.wait_deadline"
        )),
        1005
    );
    assert_eq!(
        int(get(&sdk, "wait_time_sequence.frames.2.tasks.A.vars.1001")),
        9
    );
    assert_eq!(
        ints(get(&sdk, "cg_query_sequence.frames.0.queries")),
        vec![1, 1, 1]
    );
    assert_eq!(
        int(get(&sdk, "cg_query_sequence.frames.0.tasks.A.vars.1001")),
        1
    );
    assert_eq!(
        ints(get(
            &sdk,
            "query_branch_sequence.existing_layer.frames.0.queries"
        )),
        vec![1]
    );
    assert_eq!(
        int(get(
            &sdk,
            "query_branch_sequence.existing_layer.frames.0.tasks.A.vars.1001"
        )),
        1
    );
    assert_eq!(
        int(get(
            &sdk,
            "query_branch_sequence.existing_layer.frames.0.tasks.A.vars.1002"
        )),
        11
    );
    assert_eq!(
        get(&sdk, "query_branch_sequence.missing_layer.frames.0.queries"),
        "[]"
    );
    assert_eq!(
        int(get(
            &sdk,
            "query_branch_sequence.missing_layer.frames.0.tasks.A.vars.1001"
        )),
        0
    );
    assert_eq!(
        int(get(
            &sdk,
            "query_branch_sequence.missing_layer.frames.0.tasks.A.vars.1002"
        )),
        22
    );
    assert_eq!(
        int(get(&sdk, "real_script_yst00076.frames.0.tasks.A.pc")),
        73
    );
    assert_eq!(
        get(&sdk, "real_script_yst00076.frames.0.tasks.A.vars.1137"),
        "\"array:1:128x128:16384:5bcdc45168d3bd9b46519521183dac585f55d9dbb951f5c239e18d7638840b43\""
    );
    assert_eq!(
        get(&sdk, "real_script_yst00076.frames.0.tasks.A.vars.1138"),
        "\"array:3:128x128:16384:06632ccaf4c841753279c8c8ebc810df299fea775781c796f62f0aa6b03f14ab\""
    );
    assert_eq!(
        int(get(&sdk, "real_script_yst00076.nonzero_cells.1137.3843")),
        6
    );
    assert_eq!(
        get(&sdk, "real_script_yst00076.nonzero_cells.1138.3841"),
        "\"cg/thumb_cg/\""
    );
    assert_eq!(
        int(get(&sdk, "real_script_yst00076.frames.0.commands.72.pc")),
        73
    );
    assert_eq!(
        int(get(&sdk, "real_script_yst00082.frames.0.tasks.A.pc")),
        3
    );
    assert_eq!(
        get(&sdk, "real_script_yst00082.frames.0.tasks.A.vars.1137"),
        "\"array:1:128x128:16384:0605a32fc236c651f89d1189f5368604ed70ad70b396415305880ac4ec19780c\""
    );
    assert_eq!(
        get(&sdk, "real_script_yst00082.frames.0.tasks.A.vars.1138"),
        "\"array:3:128x128:16384:067738567ddf56175c101557c585baee1ed2ca2bc8e710543f3fdce03687e5c7\""
    );
    assert_eq!(
        get(&sdk, "real_script_yst00082.nonzero_cells.1138.2433"),
        "\"op\""
    );
    assert_eq!(
        get(&sdk, "real_script_yst00082.nonzero_cells.1138.2434"),
        "\"http://entacom.org/clockup/dl_enquete.htm\""
    );
    assert_eq!(
        get(&sdk, "label_flow_sequence.gosub.label"),
        "\"es._strlen\""
    );
    assert_eq!(
        int(get(&sdk, "label_flow_sequence.gosub.label_index")),
        1865
    );
    assert_eq!(int(get(&sdk, "label_flow_sequence.gosub.target_pc")), 270);
    assert_eq!(
        int(get(&sdk, "label_flow_sequence.gosub.target_script")),
        67
    );
    assert_eq!(int(get(&sdk, "label_flow_sequence.gosub.gosub_depth")), 1);
    assert_eq!(int(get(&sdk, "label_flow_sequence.go.gosub_depth")), 0);
    assert_eq!(
        int(get(&sdk, "label_flow_sequence.go.frames.0.sentinel.0.pc")),
        270
    );
    assert_eq!(int(get(&sdk, "cross_script_sequence.label_index")), 177);
    assert_eq!(int(get(&sdk, "cross_script_sequence.target_script")), 88);
    assert_eq!(get(&sdk, "cross_script_sequence.script_ids"), "[0,88]");
    assert_eq!(int(get(&sdk, "cross_script_sequence.task_script")), 0);
    assert_eq!(
        int(get(&sdk, "cross_script_sequence.nonzero_cells.1137.2561")),
        200
    );
    assert_eq!(
        int(get(
            &sdk,
            "cross_script_sequence.frames.0.tasks.A.vars.1001"
        )),
        7
    );
    let order = strings(get(&sdk, "scheduler_order.order"));
    let mut s = Scheduler::new();
    for name in order.iter().rev() {
        s.spawn(seed(name));
    }
    let mut exec = MockExec::new();
    for name in order.iter().rev() {
        exec = exec.script(name, vec![StepOutcome::Yield]);
    }
    s.tick_frame(&mut exec, 0);
    assert_eq!(exec.calls, order);
    let mut s = Scheduler::new();
    s.spawn(seed("A"));
    s.node_mut("A").unwrap().wait_frames = 2;
    let mut exec = MockExec::new().script("A", vec![StepOutcome::Yield; 2]);
    s.tick_frame(&mut exec, 0);
    assert!(exec.calls.is_empty());
    assert_eq!(s.node_mut("A").unwrap().wait_frames, 1);
    s.tick_frame(&mut exec, 0);
    assert_eq!(exec.calls, vec!["A".to_string()]);
    assert_eq!(s.node_mut("A").unwrap().wait_frames, 0);
}

#[test]
fn fixed_seed_randomized_scheduler_matches_reference_order_and_wait_gates() {
    const SEED: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut rng = SEED;
    for trial in 0..64u64 {
        let mut next = || {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng
        };
        let count = 3 + (next() as usize % 4);
        let priorities = [-5i64, 0, 1, 1, 50, 100];
        let mut nodes: Vec<(i64, usize, String, u32, Option<u32>)> = Vec::new();
        let mut s = Scheduler::new();
        let mut exec = MockExec::new();
        for i in 0..count {
            let id = format!("t{i}");
            let priority = priorities[(next() as usize) % priorities.len()];
            let wait = (next() % 4) as u32;
            let deadline = if next() & 1 == 0 {
                Some(100 + (next() % 5) as u32)
            } else {
                None
            };
            s.spawn(seed_z(&id, priority));
            s.node_mut(&id).unwrap().wait_frames = wait;
            s.node_mut(&id).unwrap().deadline_ms = deadline;
            nodes.push((priority, i, id.clone(), wait, deadline));
            exec = exec.script(&id, vec![StepOutcome::Yield; 5]);
        }
        for frame in 0..4u32 {
            let now = 98 + frame * 2;
            for (_, _, _, wait, deadline) in nodes.iter_mut() {
                *wait = wait.saturating_sub(1);
                if let Some(at) = *deadline {
                    if now >= at {
                        *deadline = None;
                    }
                }
            }
            let mut order: Vec<&(i64, usize, String, u32, Option<u32>)> = nodes.iter().collect();
            order.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
            let expected: Vec<String> = order
                .into_iter()
                .filter(|(_, _, _, wait, deadline)| {
                    *wait == 0 && deadline.is_none_or(|at| now >= at)
                })
                .map(|(_, _, id, _, _)| id.clone())
                .collect();
            exec.calls.clear();
            s.tick_frame(&mut exec, now);
            assert_eq!(
                exec.calls, expected,
                "seed {SEED:#x} trial {trial} frame {frame}"
            );
        }
    }
}

#[test]
fn main_task_defaults_to_priority_100_and_id_system() {
    let seed = TaskSeed::main(0, 0);
    assert_eq!(seed.id, "SYSTEM");
    assert_eq!(seed.priority, 100);
}

#[test]
fn pump_without_budget() {
    let mut s = Scheduler::new();
    s.spawn(seed("a"));
    let mut v = vec![StepOutcome::Continue; 5000];
    v.push(StepOutcome::Yield);
    let mut exec = MockExec::new().script("a", v);
    let r = s.tick_frame(&mut exec, 0);
    assert_eq!(r.commands_pumped, 5001);
}

#[test]
fn natural_finish_is_visible_to_next_task_in_same_frame() {
    let mut s = Scheduler::new();
    s.spawn(seed_z("a", 2));
    s.spawn(seed_z("b", 1));
    let mut exec = MockExec::new()
        .script("a", vec![StepOutcome::Finish])
        .script("b", vec![StepOutcome::Yield]);
    s.tick_frame(&mut exec, 0);
    let (_, b_view) = exec
        .unfinished_at_call
        .iter()
        .find(|(id, _)| id == "b")
        .expect("b must be pumped in the same logical frame");
    assert!(
        !b_view.iter().any(|id| id == "a"),
        "after A returns naturally, B in the same frame must see A ended (TASKINFO EXIST=0); actual view {b_view:?}"
    );
}

#[test]
fn error_finish_is_visible_to_next_task_in_same_frame() {
    let mut s = Scheduler::new();
    s.spawn(seed_z("a", 2));
    s.spawn(seed_z("b", 1));
    let mut exec = MockExec::new()
        .fail_once("a", "boom")
        .script("b", vec![StepOutcome::Yield]);
    let r = s.tick_frame(&mut exec, 0);
    assert_eq!(r.errors.len(), 1, "errors must be recorded");
    let (_, b_view) = exec
        .unfinished_at_call
        .iter()
        .find(|(id, _)| id == "b")
        .expect("b must be pumped in the same logical frame");
    assert!(
        !b_view.iter().any(|id| id == "a"),
        "after A ends with an error, B in the same frame must see A ended; actual view {b_view:?}"
    );
}

#[test]
fn vm_scenario_boot_title_1000_matches_port_and_game() {
    use yu_test_support::evidence::get;

    let port = evidence!("vm_scenario_boot_title_1000_port.flat.tsv");
    let unicorn = evidence!("vm_scenario_boot_title_1000_unicorn.flat.tsv");
    let game = evidence!("vm_scenario_boot_title_1000_game.flat.tsv");
    let summary = repo_str!("/reverse/evidence/vm_scenario_boot_title_1000.json");
    assert!(summary.contains("\"commands\": 1000"));
    assert!(summary.contains("\"identical\": true"));
    assert_eq!(port.len(), 17_000);
    assert_eq!(port.len(), unicorn.len());
    assert_eq!(port.len(), game.len());
    for (path, value) in &port {
        assert_eq!(get(&unicorn, path), value, "unicorn {path}");
        assert_eq!(get(&game, path), value, "game {path}");
    }
    assert_eq!(get(&port, "command.0.script"), "112");
    assert_eq!(get(&port, "command.0.pc"), "0");
    assert_eq!(get(&port, "command.0.name"), "GO");
    assert_eq!(get(&port, "command.0.store_slots"), "193");
    assert_eq!(get(&port, "command.0.priority"), "100");
    assert_eq!(get(&port, "command.999.store_slots"), "588");
}

#[test]
fn vm_scenario_boot_title_55435_matches_real_asset_branch() {
    use yu_test_support::evidence::get;

    let evidence = evidence!("vm_scenario_boot_title_55435.flat.tsv");
    let summary = repo_str!("/reverse/evidence/vm_scenario_boot_title_55435.json");
    assert!(summary.contains("\"commands\": 55435"));
    assert!(summary.contains("\"command_identity_identical\": true"));
    assert_eq!(get(&evidence, "prefix.commands"), "55435");
    assert_eq!(get(&evidence, "prefix.port_commands"), "55435");
    assert_eq!(get(&evidence, "prefix.command_identity_identical"), "true");
    assert_eq!(get(&evidence, "prefix.first_difference"), "null");
    assert_eq!(get(&evidence, "prefix.last_command"), "[0,1999,\"IFEND\"]");
    assert_eq!(
        get(&evidence, "prefix.variables"),
        "{\"1462\":128.0,\"1463\":768.0,\"1464\":5992322.0}"
    );
}

#[test]
fn vm_scenario_boot_title_450000_matches_after_fileinfo_vfs_fix() {
    use yu_test_support::evidence::get;

    let evidence = evidence!("vm_scenario_boot_title_450000.flat.tsv");
    let summary = repo_str!("/reverse/evidence/vm_scenario_boot_title_450000.json");
    assert!(summary.contains("\"commands\": 450000"));
    assert!(summary.contains("\"command_identity_identical\": true"));
    assert_eq!(get(&evidence, "prefix.commands"), "450000");
    assert_eq!(get(&evidence, "prefix.port_commands"), "450000");
    assert_eq!(get(&evidence, "prefix.command_identity_identical"), "true");
    assert_eq!(get(&evidence, "prefix.first_difference"), "null");
    assert_eq!(get(&evidence, "prefix.last_command"), "[0,2380,\"LET\"]");
    assert_eq!(
        get(&evidence, "prefix.variables"),
        "{\"1799\":\"ES.FIRST.LOOP\"}"
    );
}
