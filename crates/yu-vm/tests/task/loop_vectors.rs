use yu_test_support::evidence;
use yu_vm::task::Scheduler;
use yu_vm::task::StepOutcome;

use crate::MockExec;
use crate::seed;
use crate::support::strings;

#[test]
fn vm_task_loop_vectors_match_port_let_wait_and_pump_order() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::ints;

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
        int(get(&sdk, "fileinfo_filesystem_sequence.frames.0.tasks.A.vars.1001")),
        0
    );
    assert_eq!(
        int(get(&sdk, "fileinfo_filesystem_sequence.frames.0.tasks.A.vars.1002")),
        1
    );
    assert_eq!(
        int(get(&sdk, "fileinfo_filesystem_sequence.frames.0.tasks.A.vars.1003")),
        1
    );
    assert_eq!(get(&sdk, "fileinfo_filesystem_sequence.vfs_lookups.2.exists"), "true");
    assert_eq!(get(&sdk, "fileinfo_filesystem_sequence.vfs_lookups.0.exists"), "false");
    assert_eq!(get(&sdk, "fileinfo_filesystem_sequence.vfs_lookups.1.exists"), "true");
    assert_eq!(int(get(&sdk, "scheduler_rerun.frames.0.scheduler_passes")), 2);
    assert_eq!(int(get(&sdk, "scheduler_rerun.frames.0.tasks.A.vars.1001")), 7);
    assert_eq!(int(get(&sdk, "ysv_string_initializers.declarations")), 2662);
    assert_eq!(get(&sdk, "ysv_string_initializers.init_eval_errors"), "[]");
    assert_eq!(int(get(&sdk, "let_sequence.frames.0.tasks.A.vars.1001")), 30);
    assert_eq!(int(get(&sdk, "timestamp_skip_sequence.frames.0.tasks.A.vars.1001")), 0);
    assert_eq!(int(get(&sdk, "timestamp_skip_sequence.frames.1.tasks.A.vars.1001")), 5);
    assert_eq!(
        int(get(&sdk, "wait_frame_time_precedence.frames.0.tasks.A.wait_frames")),
        2
    );
    assert_eq!(
        int(get(&sdk, "wait_frame_time_precedence.frames.0.tasks.A.wait_deadline")),
        0
    );
    assert_eq!(
        int(get(&sdk, "wait_frame_time_precedence.frames.2.tasks.A.vars.1001")),
        7
    );
    assert_eq!(int(get(&sdk, "text_click_wait_sequence.frames.0.tasks.A.vars.1001")), 0);
    assert_eq!(int(get(&sdk, "text_click_wait_sequence.frames.1.tasks.A.vars.1001")), 5);
    assert_eq!(int(get(&sdk, "long_burst_sequence.frames.0.tasks.A.pc")), 1100);
    assert_eq!(int(get(&sdk, "long_burst_sequence.frames.0.sentinel.0.pc")), 1100);
    assert_eq!(int(get(&sdk, "per_command_state_sequence.frames.0.commands.0.pc")), 1);
    assert_eq!(
        int(get(&sdk, "per_command_state_sequence.frames.0.commands.0.frame_ts")),
        0
    );
    assert_eq!(
        int(get(&sdk, "per_command_state_sequence.frames.0.commands.0.clock")),
        0
    );
    assert_eq!(
        get(&sdk, "per_command_state_sequence.frames.0.commands.0.task_order"),
        "[\"A\"]"
    );
    assert_eq!(
        int(get(&sdk, "per_command_state_sequence.frames.0.commands.1.wait_frames")),
        2
    );
    assert_eq!(
        int(get(&sdk, "per_command_state_sequence.frames.2.commands.0.vars.1001")),
        5
    );
    assert_eq!(
        int(get(&sdk, "per_command_state_sequence.frames.2.commands.1.vars.1001")),
        6
    );
    assert_eq!(int(get(&sdk, "cursor_edge_poll_sequence.top_left.edge_flags")), 1);
    assert_eq!(int(get(&sdk, "cursor_edge_poll_sequence.bottom_right.edge_flags")), 8);
    assert_eq!(int(get(&sdk, "cursor_edge_poll_sequence.interior.edge_flags")), 0);
    assert_eq!(int(get(&sdk, "end_command_sequence.frames.0.tasks.A.vars.1001")), 3);
    assert_eq!(int(get(&sdk, "end_command_sequence.frames.0.tasks.B.vars.1002")), 0);
    assert_eq!(int(get(&sdk, "end_command_sequence.frames.1.tasks.B.vars.1002")), 9);
    assert_eq!(
        int(get(
            &sdk,
            "multi_task_timer_wait_sequence.frames.0.tasks.A.wait_deadline"
        )),
        1005
    );
    assert_eq!(
        get(&sdk, "multi_task_timer_wait_sequence.frames.0.commands.0.task_order"),
        "[\"B\",\"A\"]"
    );
    assert_eq!(
        int(get(&sdk, "multi_task_timer_wait_sequence.frames.2.tasks.A.vars.1001")),
        9
    );
    assert_eq!(int(get(&sdk, "loop_control_sequence.frames.0.tasks.A.vars.1001")), 3);
    assert_eq!(int(get(&sdk, "loop_control_sequence.frames.0.tasks.A.pc")), 3);
    assert_eq!(int(get(&sdk, "wait_frame_sequence.frames.0.tasks.A.wait_frames")), 2);
    assert_eq!(int(get(&sdk, "wait_frame_sequence.frames.0.tasks.A.vars.1001")), 5);
    assert_eq!(int(get(&sdk, "wait_frame_sequence.frames.1.tasks.A.wait_frames")), 1);
    assert_eq!(int(get(&sdk, "wait_frame_sequence.frames.2.tasks.A.vars.1001")), 12);
    assert_eq!(
        int(get(&sdk, "wait_time_sequence.frames.0.tasks.A.wait_deadline")),
        1005
    );
    assert_eq!(int(get(&sdk, "wait_time_sequence.frames.2.tasks.A.vars.1001")), 9);
    assert_eq!(ints(get(&sdk, "cg_query_sequence.frames.0.queries")), vec![1, 1, 1]);
    assert_eq!(int(get(&sdk, "cg_query_sequence.frames.0.tasks.A.vars.1001")), 1);
    assert_eq!(
        ints(get(&sdk, "query_branch_sequence.existing_layer.frames.0.queries")),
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
    assert_eq!(get(&sdk, "query_branch_sequence.missing_layer.frames.0.queries"), "[]");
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
    assert_eq!(int(get(&sdk, "real_script_yst00076.frames.0.tasks.A.pc")), 73);
    assert_eq!(
        get(&sdk, "real_script_yst00076.frames.0.tasks.A.vars.1137"),
        "\"array:1:128x128:16384:5bcdc45168d3bd9b46519521183dac585f55d9dbb951f5c239e18d7638840b43\""
    );
    assert_eq!(
        get(&sdk, "real_script_yst00076.frames.0.tasks.A.vars.1138"),
        "\"array:3:128x128:16384:06632ccaf4c841753279c8c8ebc810df299fea775781c796f62f0aa6b03f14ab\""
    );
    assert_eq!(int(get(&sdk, "real_script_yst00076.nonzero_cells.1137.3843")), 6);
    assert_eq!(
        get(&sdk, "real_script_yst00076.nonzero_cells.1138.3841"),
        "\"cg/thumb_cg/\""
    );
    assert_eq!(int(get(&sdk, "real_script_yst00076.frames.0.commands.72.pc")), 73);
    assert_eq!(int(get(&sdk, "real_script_yst00082.frames.0.tasks.A.pc")), 3);
    assert_eq!(
        get(&sdk, "real_script_yst00082.frames.0.tasks.A.vars.1137"),
        "\"array:1:128x128:16384:0605a32fc236c651f89d1189f5368604ed70ad70b396415305880ac4ec19780c\""
    );
    assert_eq!(
        get(&sdk, "real_script_yst00082.frames.0.tasks.A.vars.1138"),
        "\"array:3:128x128:16384:067738567ddf56175c101557c585baee1ed2ca2bc8e710543f3fdce03687e5c7\""
    );
    assert_eq!(get(&sdk, "real_script_yst00082.nonzero_cells.1138.2433"), "\"op\"");
    assert_eq!(
        get(&sdk, "real_script_yst00082.nonzero_cells.1138.2434"),
        "\"http://entacom.org/clockup/dl_enquete.htm\""
    );
    assert_eq!(get(&sdk, "label_flow_sequence.gosub.label"), "\"es._strlen\"");
    assert_eq!(int(get(&sdk, "label_flow_sequence.gosub.label_index")), 1865);
    assert_eq!(int(get(&sdk, "label_flow_sequence.gosub.target_pc")), 270);
    assert_eq!(int(get(&sdk, "label_flow_sequence.gosub.target_script")), 67);
    assert_eq!(int(get(&sdk, "label_flow_sequence.gosub.gosub_depth")), 1);
    assert_eq!(int(get(&sdk, "label_flow_sequence.go.gosub_depth")), 0);
    assert_eq!(int(get(&sdk, "label_flow_sequence.go.frames.0.sentinel.0.pc")), 270);
    assert_eq!(int(get(&sdk, "cross_script_sequence.label_index")), 177);
    assert_eq!(int(get(&sdk, "cross_script_sequence.target_script")), 88);
    assert_eq!(get(&sdk, "cross_script_sequence.script_ids"), "[0,88]");
    assert_eq!(int(get(&sdk, "cross_script_sequence.task_script")), 0);
    assert_eq!(int(get(&sdk, "cross_script_sequence.nonzero_cells.1137.2561")), 200);
    assert_eq!(int(get(&sdk, "cross_script_sequence.frames.0.tasks.A.vars.1001")), 7);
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
