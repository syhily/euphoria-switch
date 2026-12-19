use yu_test_support::evidence;
use yu_vm::task::Scheduler;
use yu_vm::task::StepOutcome;
use yu_vm::task::TaskExecutor;
use yu_vm::task::TaskNode;
use yu_vm::task::TaskView;

use crate::MockExec;
use crate::seed;
use crate::seed_z;
use crate::support::strings;

#[test]
fn scheduler_vectors_match_0474_pass_gates() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::ints;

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
            s.node_mut("B").unwrap().wait_frames = int(get(&sched, &format!("{base}.wait_before"))) as u32;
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
        assert_eq!(get(&sched, "frame_timestamp_skip.skipped").trim_matches('"'), "B");
        assert_eq!(ints(get(&sched, "frame_timestamp_skip.global_timestamp")), vec![2, 0]);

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
