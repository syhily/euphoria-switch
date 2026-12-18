use yu_log::sink::*;
use yu_log::{code, Boundary, Diag};

fn diag(msg: &str) -> Diag {
    Diag::recoverable(code::vfs::MISSING, Boundary::Data).with_detail(msg)
}

#[test]
fn memory_sink_collects_and_drains() {
    let mut sink = MemorySink::new();
    sink.emit(&diag("a")).unwrap();
    sink.emit(&diag("b")).unwrap();
    assert_eq!(sink.len(), 2);
    assert_eq!(sink.take().len(), 2);
    assert!(sink.is_empty());
}

#[test]
fn jsonl_sink_writes_parseable_lines() {
    let mut sink = JsonlSink::new(Vec::<u8>::new());
    sink.emit(&diag("a")).unwrap();
    sink.emit(&diag("b")).unwrap();
    sink.flush().unwrap();
    let bytes = sink.into_inner();
    let text = String::from_utf8(bytes).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2);
    for line in lines {
        let parsed = Diag::from_json_line(line).unwrap();
        assert_eq!(parsed.code, code::vfs::MISSING);
    }
}
