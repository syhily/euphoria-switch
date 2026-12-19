use yu_test_support::evidence;
use yu_test_support::repo_str;
use yu_vm::task::Scheduler;
use yu_vm::task::StepOutcome;
use yu_vm::task::TaskSeed;

use crate::MockExec;
use crate::seed;
use crate::seed_z;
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
                .filter(|(_, _, _, wait, deadline)| *wait == 0 && deadline.is_none_or(|at| now >= at))
                .map(|(_, _, id, _, _)| id.clone())
                .collect();
            exec.calls.clear();
            s.tick_frame(&mut exec, now);
            assert_eq!(exec.calls, expected, "seed {SEED:#x} trial {trial} frame {frame}");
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
    assert_eq!(get(&evidence, "prefix.variables"), "{\"1799\":\"ES.FIRST.LOOP\"}");
}
