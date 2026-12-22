#![allow(clippy::unwrap_used)]

use yu_model::event::ArgValue;
use yu_model::event::VmEvent;
use yu_model::json::event_line;
use yu_model::json::to_jsonl;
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
fn jsonl_is_newline_terminated() {
    let s = to_jsonl(&[VmEvent::End {
        frame: 0,
        restart: false,
    }]);
    assert!(s.ends_with('\n'));
    assert_eq!(s.matches('\n').count(), 1);
}
