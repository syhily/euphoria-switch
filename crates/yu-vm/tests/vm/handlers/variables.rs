use yu_test_support::evidence;
use yu_test_support::evidence::get;

use yu_vm::vm::handlers::variables::writable_pad_name;
#[test]
fn pad_number_is_read_only_while_pad_counters_remain_writable() {
    assert!(!writable_pad_name("_PAD_NUMBER"));
    assert!(writable_pad_name("_PAD_UP"));
    assert!(writable_pad_name("_PADNUM_BUTTON1"));
    assert!(!writable_pad_name("_KEY_A"));
}

#[test]
fn task_scriptpos_vectors_match_the_task_handler_contract() {
    let sdk = evidence!("p2_system_media_vectors.flat.tsv");
    let game = evidence!("p2_system_media_vectors_game.flat.tsv");
    for (path, value) in &sdk {
        if path.starts_with("task_scriptpos.") {
            assert_eq!(get(&game, path), value, "{path}");
        }
    }
    assert_eq!(get(&sdk, "task_scriptpos.ret"), "0");
    assert_eq!(get(&sdk, "task_scriptpos.script"), "0");
    assert_eq!(get(&sdk, "task_scriptpos.pc"), "291");
    assert_eq!(get(&sdk, "task_scriptpos.text_line"), "55");
    assert_eq!(get(&sdk, "task_scriptpos.if_depth"), "0");
    assert_eq!(get(&sdk, "task_scriptpos.gosub_depth"), "0");
    assert_eq!(get(&sdk, "task_scriptpos.loop_depth"), "0");
    assert_eq!(get(&sdk, "task_scriptpos.if_entry.if_depth"), "1");
    assert_eq!(get(&sdk, "task_scriptpos.if_entry.if_loop_depth"), "3");
    assert_eq!(get(&sdk, "task_scriptpos.if_entry.if_entry_pc"), "256");
    assert_eq!(get(&sdk, "task_scriptpos.if_entry.if_end_pc"), "512");
    assert_eq!(get(&sdk, "task_scriptpos.gosub_entry.gosub_depth"), "1");
    assert_eq!(get(&sdk, "task_scriptpos.gosub_entry.gosub_if_depth"), "2");
    assert_eq!(
        get(&sdk, "task_scriptpos.gosub_entry.gosub_loop_depth"),
        "3"
    );
    assert_eq!(
        get(&sdk, "task_scriptpos.gosub_entry.gosub_return_pc"),
        "16384"
    );
    assert_eq!(
        get(&sdk, "task_scriptpos.gosub_entry.gosub_return_script"),
        "7"
    );
    assert_eq!(get(&sdk, "task_scriptpos.loop_entry.loop_depth"), "1");
    assert_eq!(get(&sdk, "task_scriptpos.loop_entry.loop_if_depth"), "4");
    assert_eq!(get(&sdk, "task_scriptpos.loop_entry.loop_body_pc"), "768");
    assert_eq!(get(&sdk, "task_scriptpos.loop_entry.loop_end_pc"), "1280");
    assert_eq!(get(&sdk, "task_scriptpos.loop_entry.loop_counter"), "1");
    assert_eq!(get(&sdk, "task_scriptpos.loop_entry.loop_limit"), "10");
}
