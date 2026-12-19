use yu_model::event::ArgValue;
use yu_model::event::VmEvent;
use yu_model::json::*;
use yu_model::value::Value;

#[test]
fn stable_line_for_command() {
    let ev = VmEvent::Command {
        frame: 3,
        script: 7,
        pc: 12,
        name: "LET".to_string(),
        args: vec![
            ArgValue::new(0, Value::Int(1)),
            ArgValue::new(1, Value::Str(b"abc".to_vec())),
        ],
    };
    assert_eq!(
        event_line(&ev),
        "{\"frame\":3,\"sub\":\"vm\",\"kind\":\"command\",\"script\":7,\"pc\":12,\
             \"name\":\"LET\",\"args\":[{\"slot\":0,\"value\":{\"t\":\"int\",\"v\":1}},\
             {\"slot\":1,\"value\":{\"t\":\"str\",\"v\":\"abc\"}}]}"
    );
}

#[test]
fn stable_line_for_command_state() {
    let ev = VmEvent::CommandState {
        frame: 1,
        script: 7,
        pc: 9,
        name: "GOSUB".to_string(),
        task: "SYSTEM".to_string(),
        wait_frames: 0,
        deadline_ms: None,
        priority: 100,
        enabled: true,
        active: true,
        finished: false,
        task_order: vec!["SYSTEM".to_string()],
        if_depth: 0,
        loop_depth: 0,
        gosub_depth: 1,
        now_ms: 0,
        store_slots: 193,
        store_generation: 193,
        store_fingerprint: "ab".repeat(32),
    };
    assert_eq!(
        event_line(&ev),
        "{\"frame\":1,\"sub\":\"vm\",\"kind\":\"command_state\",\"script\":7,\"pc\":9,\
             \"name\":\"GOSUB\",\"task\":\"SYSTEM\",\"wait_frames\":0,\"deadline_ms\":null,\
             \"priority\":100,\"enabled\":true,\"active\":true,\"finished\":false,\
             \"task_order\":[\"SYSTEM\"],\"if_depth\":0,\"loop_depth\":0,\"gosub_depth\":1,\
             \"now_ms\":0,\"store_slots\":193,\"store_generation\":193,\
             \"store_fingerprint\":\"abababababababababababababababababababababababababababababababab\"}"
    );
}

#[test]
fn jsonl_is_newline_terminated() {
    let s = to_jsonl(&[VmEvent::End {
        frame: 0,
        restart: false,
    }]);
    assert!(s.ends_with('\n'));
    assert_eq!(s.matches('\n').count(), 1);
}
