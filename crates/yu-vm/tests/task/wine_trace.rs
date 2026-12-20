use yu_model::tables::keyword_range_check;
use yu_vm::task::Effect;
use yu_vm::task::Scheduler;
use yu_vm::task::StepOutcome;
use yu_vm::task::TaskExecutor;
use yu_vm::task::TaskNode;
use yu_vm::task::TaskSeed;
use yu_vm::task::TaskView;

struct SliceExec {
    error_stop_calls: usize,
    dispatch_calls: usize,
    next_insn_calls: usize,
    range_reporter_calls: usize,
    stop_store_calls: usize,
    stop_byte: i64,
    write_flag: i64,
    call_range_reporter: bool,
    enter_scheduler_dispatch: bool,
}

impl SliceExec {
    fn write_stop_byte(&mut self, value: i64) {
        self.stop_byte = value;
        self.stop_store_calls += 1;
    }
}

impl TaskExecutor for SliceExec {
    fn step_command(&mut self, task: &mut TaskNode) -> Result<StepOutcome, String> {
        if task.pc == 0 {
            if self.call_range_reporter {
                self.range_reporter_calls += 1;
                self.write_stop_byte(self.write_flag);
            }
            if self.enter_scheduler_dispatch {
                self.dispatch_calls += 1;
                let err = keyword_range_check(4, 99, 1280, 720).expect_err("kind 4 rejects 99");
                if err.error_code == 0x18a88 && self.write_flag != 0 {
                    self.error_stop_calls += 1;
                    task.pc += 1;
                    return Err(format!("{:#x}", err.error_code));
                }
            }
            task.pc = 1;
            if self.stop_byte != 0 {
                return Ok(StepOutcome::Yield);
            }
            return Ok(StepOutcome::Continue);
        }
        self.next_insn_calls += 1;
        task.pc += 1;
        Ok(StepOutcome::Finish)
    }

    fn sync_task_view(&mut self, _view: Vec<TaskView>) {}
    fn drain_effects(&mut self) -> Vec<Effect> {
        Vec::new()
    }
    fn task_removed(&mut self, _id: &str) {}
}

#[test]
fn wine_trace_summary_scenarios_and_dr_counters_are_consistent() {
    let summary = yu_test_support::repo_json!("/reverse/claims/wine_trace_summary.json");
    assert_eq!(summary.get("mismatched_fields").and_then(|v| v.as_u64()), Some(0));
    assert_eq!(summary.get("total_scenarios").and_then(|v| v.as_u64()), Some(8));

    let scenarios = summary.get("scenarios").and_then(|v| v.as_array()).unwrap();
    assert_eq!(scenarios.len(), 8);
    for s in scenarios {
        let scenario_name = s.get("scenario").and_then(|v| v.as_str()).unwrap();
        assert_eq!(
            s.get("matched_cases").and_then(|v| v.as_u64()),
            s.get("wine_cases").and_then(|v| v.as_u64()),
            "{scenario_name}"
        );
        assert_eq!(s.get("mismatched_fields").and_then(|v| v.as_u64()), Some(0));
        let dr_hits = s.get("dr_hits").and_then(|v| v.as_object());
        if let Some(dr) = dr_hits {
            let hits_sum: u64 = dr.values().filter_map(|v| v.as_u64()).sum();
            assert_eq!(
                hits_sum, 28,
                "{scenario_name} bp0..bp3 sum equals step_events from launcher.c"
            );
        }
    }

    let w2_cases: Vec<&yu_format::json::Value> =
        scenarios.iter().filter(|s| s.get("dr_bp_vas_hex").is_some()).collect();
    assert_eq!(w2_cases.len(), 2);

    for w2 in w2_cases {
        let dr_hits = w2.get("dr_hits").and_then(|v| v.as_object()).unwrap();
        assert_eq!(dr_hits.get("stop_store").and_then(|v| v.as_u64()), Some(15));
        assert_eq!(dr_hits.get("range_reporter").and_then(|v| v.as_u64()), Some(11));
        assert_eq!(dr_hits.get("sched_dispatch_call").and_then(|v| v.as_u64()), Some(2));
        assert_eq!(dr_hits.get("next_insn_ifblend").and_then(|v| v.as_u64()), Some(0));
        assert_eq!(w2.get("wine_text_code_bytes_written").and_then(|v| v.as_u64()), Some(0));
        assert_eq!(
            w2.get("hw_breakpoint_evidence_ok").and_then(|v| v.as_bool()),
            Some(true)
        );
        assert_eq!(w2.get("expected_next_insn_hits").and_then(|v| v.as_u64()), Some(0));
        assert_eq!(w2.get("expected_sched_dispatch_hits").and_then(|v| v.as_u64()), Some(2));
        assert_eq!(w2.get("unicorn_cases").and_then(|v| v.as_u64()), Some(15));
        assert_eq!(w2.get("non_fault_completed_wine").and_then(|v| v.as_u64()), Some(14));
        assert_eq!(w2.get("completed_cases_wine").and_then(|v| v.as_u64()), Some(15));
        let bp_vas = w2.get("dr_bp_vas_hex").and_then(|v| v.as_array()).unwrap();
        assert_eq!(bp_vas.len(), 4);
    }
}

#[test]
fn scheduler_slice_termination_matches_reporter_stop_byte_semantics() {
    for flag in [0i64, 1, 2, 127] {
        for init in [0i64, 7] {
            let mut sched = Scheduler::new();
            sched.spawn(TaskSeed::main(0, 0));
            let mut exec = SliceExec {
                error_stop_calls: 0,
                dispatch_calls: 0,
                next_insn_calls: 0,
                range_reporter_calls: 0,
                stop_store_calls: 0,
                stop_byte: init,
                write_flag: flag,
                call_range_reporter: true,
                enter_scheduler_dispatch: false,
            };
            let report = sched.tick_frame(&mut exec, 16);
            assert!(report.errors.is_empty());
            assert_eq!(exec.range_reporter_calls, 1);
            assert_eq!(exec.stop_store_calls, 1);
            assert_eq!(exec.stop_byte, flag, "reporter writes flag verbatim into stop byte");
            if flag != 0 {
                assert_eq!(
                    exec.next_insn_calls, 0,
                    "nonzero stop byte halts slice before next IFBLEND"
                );
            } else {
                assert_eq!(exec.next_insn_calls, 1, "flag=0 continues to the next instruction");
            }
        }
    }

    for sched_stop in [true, false] {
        let mut sched = Scheduler::new();
        sched.spawn(TaskSeed::main(0, 0));
        let mut exec = SliceExec {
            error_stop_calls: 0,
            dispatch_calls: 0,
            next_insn_calls: 0,
            range_reporter_calls: 0,
            stop_store_calls: 0,
            stop_byte: 0,
            write_flag: if sched_stop { 1 } else { 0 },
            call_range_reporter: false,
            enter_scheduler_dispatch: true,
        };
        let report = sched.tick_frame(&mut exec, 16);
        assert_eq!(exec.dispatch_calls, 1);
        if sched_stop {
            assert!(!report.errors.is_empty());
            assert_eq!(exec.error_stop_calls, 1);
            assert_eq!(exec.next_insn_calls, 0);
        } else {
            assert!(report.errors.is_empty());
        }
    }
}

#[test]
fn wine_dialogbox_autoclose_samples_and_anti_debug_and_range_codes_match_evidence() {
    let summary = yu_test_support::repo_json!("/reverse/claims/wine_trace_summary.json");
    let samples_root = summary.get("real_dialogbox_param_a_samples").expect("samples");
    for build in ["sdk", "game"] {
        let b = samples_root.get(build).expect(build);
        assert_eq!(b.get("mismatched_fields_vs_unicorn").and_then(|v| v.as_u64()), Some(0));
        assert_eq!(
            b.get("iat_dialogboxparama_stubbed").and_then(|v| v.as_bool()),
            Some(false)
        );
        assert_eq!(b.get("completed_cases").and_then(|v| v.as_u64()), Some(6));
        let samples = b.get("samples").and_then(|v| v.as_array()).unwrap();
        assert_eq!(samples.len(), 6);

        let mut expected_stop_sum = 0i64;
        for s in samples {
            let init = s.get("init").and_then(|v| v.as_u64().map(|n| n as i64)).unwrap();
            let flag = s.get("flag").and_then(|v| v.as_u64().map(|n| n as i64)).unwrap();
            let stop_after = s.get("stop_after").and_then(|v| v.as_u64().map(|n| n as i64)).unwrap();
            let eax = s.get("eax").and_then(|v| v.as_u64()).unwrap();
            assert_eq!(eax, 0x40a);
            assert_eq!(s.get("ok").and_then(|v| v.as_bool()), Some(true));
            assert_eq!(s.get("completed").and_then(|v| v.as_u64()), Some(1));
            assert_eq!(stop_after, flag);
            assert!(init == 0 || init == 7);
            assert!(matches!(flag, 0 | 1 | 2 | 127));

            let mut sched = Scheduler::new();
            sched.spawn(TaskSeed::main(0, 0));
            let mut exec = SliceExec {
                error_stop_calls: 0,
                dispatch_calls: 0,
                next_insn_calls: 0,
                range_reporter_calls: 0,
                stop_store_calls: 0,
                stop_byte: init,
                write_flag: flag,
                call_range_reporter: true,
                enter_scheduler_dispatch: false,
            };
            sched.tick_frame(&mut exec, 16);
            assert_eq!(exec.stop_byte, stop_after);
            if stop_after != 0 {
                assert_eq!(exec.next_insn_calls, 0);
            } else {
                assert_eq!(exec.next_insn_calls, 1);
            }
            expected_stop_sum += stop_after;
        }
        assert_eq!(expected_stop_sum, 131);

        let a = summary.get("anti_debug_import_check").unwrap().get(build).unwrap();
        assert_eq!(
            a.get("w2_launch_succeeded_under_debugger").and_then(|v| v.as_bool()),
            Some(true)
        );
        assert_eq!(
            a.get("anti_debug_imports")
                .and_then(|v| v.as_array())
                .map(|arr| arr.len()),
            Some(0)
        );
    }

    assert_eq!(keyword_range_check(3, 99, 1280, 720).unwrap_err().error_code, 0x18a88);
    assert_eq!(keyword_range_check(17, 0, 1280, 720).unwrap_err().error_code, 0x18a88);
    assert_eq!(keyword_range_check(24, -2, 1280, 720).unwrap_err().error_code, 0x18a9c);
    assert_eq!(keyword_range_check(25, -1, 1280, 720).unwrap_err().error_code, 0x18aa6);
    assert_eq!(keyword_range_check(28, -1, 1280, 720).unwrap_err().error_code, 0x18b64);
    assert!(keyword_range_check(3, 0, 1280, 720).is_ok());
}
