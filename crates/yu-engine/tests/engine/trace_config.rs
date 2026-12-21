use std::path::PathBuf;

use yu_engine::engine::FrameSelection;
use yu_engine::engine::TraceConfig;

#[test]
fn default_env_trace_config_is_disabled() {
    let cfg = TraceConfig {
        command_trace: None,
        command_coverage: None,
        ..TraceConfig::default()
    };
    assert!(!cfg.enabled());
}

#[test]
fn frame_selection_parses_all_and_lists() {
    let all = FrameSelection::from_env_value(" all ");
    assert!(all.all);
    assert!(all.contains(0));
    assert!(all.contains(u64::MAX));

    let list = FrameSelection::from_env_value("1, 5, 9, bogus");
    assert!(!list.all);
    assert!(list.contains(1));
    assert!(list.contains(5));
    assert!(list.contains(9));
    assert!(!list.contains(2));
}

#[test]
fn frame_selection_contains() {
    let cfg = TraceConfig {
        frame_dump_selection: FrameSelection::from_env_value("3"),
        ..TraceConfig::default()
    };
    assert!(cfg.dumps_frame(3));
    assert!(!cfg.dumps_frame(4));

    let mut configured = TraceConfig {
        command_trace: Some(PathBuf::from("trace.jsonl")),
        ..TraceConfig::default()
    };
    assert!(configured.enabled());
    configured.command_trace = None;
    assert!(!configured.enabled());
}
