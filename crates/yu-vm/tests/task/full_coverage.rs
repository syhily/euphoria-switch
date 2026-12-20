use yu_test_support::evidence;
use yu_test_support::evidence::get;
use yu_test_support::evidence::ints;
use yu_test_support::repo_str;

fn json_string_field<'a>(json: &'a str, key: &str) -> &'a str {
    let needle = format!("\"{key}\": \"");
    let start = json
        .find(&needle)
        .unwrap_or_else(|| panic!("missing string field {key}"))
        + needle.len();
    let end = json[start..].find('"').expect("closing quote") + start;
    &json[start..end]
}

fn json_i64_field(json: &str, key: &str) -> i64 {
    let needle = format!("\"{key}\": ");
    let start = json
        .find(&needle)
        .unwrap_or_else(|| panic!("missing numeric field {key}"))
        + needle.len();
    let end = json[start..]
        .find(|c: char| !c.is_ascii_digit() && c != '-')
        .unwrap_or(json.len() - start)
        + start;
    json[start..end].parse().expect("integer field")
}

fn assert_three_way_equal(port: &[(String, String)], unicorn: &[(String, String)], game: &[(String, String)]) {
    assert_eq!(port.len(), unicorn.len());
    assert_eq!(port.len(), game.len());
    let u_map: std::collections::HashMap<&str, &str> = unicorn.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let g_map: std::collections::HashMap<&str, &str> = game.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    for (path, value) in port {
        assert_eq!(u_map.get(path.as_str()), Some(&value.as_str()), "unicorn {path}");
        assert_eq!(g_map.get(path.as_str()), Some(&value.as_str()), "game {path}");
    }
}

#[test]
fn vm_boot_complete_boot_parity_fields_and_samples() {
    let summary = repo_str!("/reverse/evidence/vm_boot_task_loop.json");
    assert!(summary.contains("\"identical\": true"));
    let port = evidence!("vm_boot_task_loop_port.flat.tsv");
    let unicorn = evidence!("vm_boot_task_loop_unicorn.flat.tsv");
    let game = evidence!("vm_boot_task_loop_game.flat.tsv");
    assert_three_way_equal(&port, &unicorn, &game);

    let chain = json_string_field(summary, "chain_sha256");
    assert_eq!(chain.len(), 64);
    assert_eq!(get(&port, "summary.0.chain_sha256"), chain);
    assert_eq!(
        get(&port, "summary.0.commands"),
        json_i64_field(summary, "commands").to_string()
    );
    assert_eq!(
        get(&port, "summary.0.store_slots"),
        json_i64_field(summary, "store_slots").to_string()
    );
    let store_sha = json_string_field(summary, "store_sha256_excl");
    assert_eq!(store_sha.len(), 64);

    assert_eq!(get(&port, "command.63.task_order"), "[\"SYSTEM\"]");
    assert_eq!(get(&port, "command.63.wait_frames"), "1");
    assert_eq!(get(&port, "command.63.deadline_ms"), "0");
    assert_eq!(get(&port, "command.63.name"), "WAIT");
    assert_eq!(get(&port, "command.63.script"), "9");
    assert_eq!(get(&port, "command.63.pc"), "121");
    assert_eq!(get(&port, "command.0.script"), "112");
    assert_eq!(get(&port, "command.0.pc"), "0");
    assert_eq!(get(&port, "command.0.store_slots"), "193");
}

#[test]
fn vm_timeline_input_and_multitask_graph_match_port_sdk_and_game() {
    let summary = repo_str!("/reverse/evidence/vm_timeline_multitask.json");
    assert!(summary.contains("\"identical\": true"));
    let port = evidence!("vm_timeline_multitask_port.flat.tsv");
    let unicorn = evidence!("vm_timeline_multitask_unicorn.flat.tsv");
    let game = evidence!("vm_timeline_multitask_game.flat.tsv");
    assert_three_way_equal(&port, &unicorn, &game);

    let chain = json_string_field(summary, "chain_sha256");
    assert_eq!(chain.len(), 64);
    assert_eq!(get(&port, "summary.0.chain_sha256"), chain);
    assert_eq!(
        get(&port, "summary.0.commands"),
        json_i64_field(summary, "commands").to_string()
    );

    let max_depths = ints(&format!(
        "[{}]",
        summary
            .split("\"max_depths\": [")
            .nth(1)
            .and_then(|tail| tail.split(']').next())
            .expect("max_depths array")
    ));
    assert_eq!(max_depths.len(), 3);
    assert!(max_depths[0] > 0, "IF nesting observed");
    assert!(max_depths[1] > 0, "LOOP nesting observed");
    assert!(max_depths[2] > 0, "GOSUB nesting observed");

    let tasks_seen = get(&port, "summary.0.tasks_seen");
    for task in [
        "SYSTEM",
        "es.IDSubTask",
        "es.IDSubTask2",
        "es.IDBtnTask",
        "es.ScenarioScript",
    ] {
        assert!(tasks_seen.contains(task), "task {task} missing from {tasks_seen}");
    }
    let switches: i64 = get(&port, "summary.0.task_switches").parse().expect("switches");
    assert!(switches >= 8, "expected multiple cross-task switches, got {switches}");

    let first_indices: Vec<i64> = (0..5)
        .map(|i| {
            get(&port, &format!("task.{i}.command_index"))
                .parse()
                .expect("command index")
        })
        .collect();
    for pair in first_indices.windows(2) {
        assert_ne!(pair[0], pair[1]);
    }
    let last_sample_idx = port.iter().filter(|(k, _)| k.ends_with(".script")).count();
    assert!(last_sample_idx > 100, "per-command sample rows recorded");
}
