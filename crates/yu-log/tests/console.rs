use std::io;
use std::io::Write;
use std::sync::{Arc, Mutex};
use yu_log::console::*;
use yu_log::{code, Boundary, Diag, Loc, Severity};

fn gfx_diag() -> Diag {
    Diag::unimplemented("gfx.imageop.unsupported", Boundary::Domain)
        .at(Loc::script("s66", None, 6028, Some("CGACT".to_string())))
        .with_detail("region partly outside source")
}

#[test]
fn line_format_matches_contract() {
    let line = format_line(12.345, "WARN", "33", "gfx", "a.b: c", false);
    assert_eq!(line, "[  +12.345s] WARN  [gfx] a.b: c");
    let line = format_line(0.1023, "INFO", "32", "host", "mounted", false);
    assert_eq!(line, "[   +0.102s] INFO  [host] mounted");
}

#[test]
fn color_wraps_time_dim_and_body_per_level() {
    let line = format_line(1.0, "ERROR", "1;31", "log-facade", "one\ntwo\n", true);
    assert_eq!(
        line,
        "\x1b[90m[   +1.000s]\x1b[0m \x1b[1;1;31mERROR\x1b[0m \x1b[90m[log-facade]\x1b[0m \
             \x1b[1;31mone\x1b[0m\n\x1b[1;31mtwo\x1b[0m\n"
    );
    let warn = format_line(12.345, "WARN", "33", "gfx", "c", true);
    assert!(
        warn.starts_with(
            "\x1b[90m[  +12.345s]\x1b[0m \x1b[1;33mWARN \x1b[0m \x1b[35m[gfx]\x1b[0m \x1b[33mc"
        ),
        "{warn}"
    );
}

#[test]
fn channel_table_covers_namespaces_and_is_unique() {
    let mut seen = std::collections::BTreeSet::new();
    for (prefix, channel) in CHANNELS {
        assert!(seen.insert(*prefix), "duplicate code prefix: {prefix}");
        assert!(!channel.is_empty());
    }
    assert_eq!(channel_for_code("gfx.imageop.region"), "gfx");
    assert_eq!(channel_for_code("rt.cmd.unknown"), "vm");
    assert_eq!(channel_for_code("snd.query.x"), "sound");
    assert_eq!(channel_for_code("mystery.code"), CHANNEL_FALLBACK);
}

#[test]
fn diag_body_carries_loc_and_count() {
    assert_eq!(
        diag_body(&gfx_diag(), 2),
        "gfx.imageop.unsupported @ s66 pc6028 x2: region partly outside source"
    );
    let bare = Diag::info("table.fallback", Boundary::Table).with_detail("hi");
    assert_eq!(diag_body(&bare, 1), "table.fallback: hi");
}

#[test]
fn min_level_gates_only_info() {
    assert!(!MinLevel::Quiet.passes(Severity::Info));
    assert!(MinLevel::Quiet.passes(Severity::Fatal));
    assert!(MinLevel::Quiet.passes(Severity::Recoverable));
    assert!(MinLevel::Quiet.passes(Severity::Unimplemented));
    for s in [
        Severity::Fatal,
        Severity::Recoverable,
        Severity::Unimplemented,
        Severity::Info,
    ] {
        assert!(MinLevel::Normal.passes(s));
    }
    assert_eq!(MinLevel::from_level_value(Some("QUIET")), MinLevel::Quiet);
    assert_eq!(MinLevel::from_level_value(Some("warn")), MinLevel::Quiet);
    assert_eq!(MinLevel::from_level_value(Some("info")), MinLevel::Normal);
    assert_eq!(MinLevel::from_level_value(None), MinLevel::Normal);
}

#[test]
fn console_aggregates_and_summarizes_by_count() {
    let mut console = Console::new(ConsoleOptions {
        live: false,
        ..Default::default()
    });
    console.emit_diag(&gfx_diag(), 1);
    console.emit_diag(&gfx_diag(), 1);
    console.emit_diag(&gfx_diag(), 1);
    let other =
        Diag::recoverable(code::vfs::MISSING, Boundary::Data).with_detail("entry not found");
    console.emit_diag(&other, 1);
    assert_eq!(console.agg_len(), 2);
    let lines = console.summary_lines();
    assert_eq!(lines.len(), 2);
    assert!(
        lines[0].contains("x3"),
        "descending by frequency: {lines:?}"
    );
    assert!(lines[0].contains("[gfx]"));
    assert!(lines[1].contains("vfs.missing"));
}

#[test]
fn live_console_suppresses_info_under_quiet_but_keeps_summary() {
    let mut console = Console::with_writer(
        ConsoleOptions {
            color: false,
            min: MinLevel::Quiet,
            live: true,
            recent_cap: 8,
            file: None,
        },
        Box::new(Vec::<u8>::new()),
    );
    let info = Diag::info("table.fallback", Boundary::Table).with_detail("lifecycle");
    console.emit_diag(&info, 1);
    assert_eq!(
        console.recent_snapshot().len(),
        0,
        "quiet suppresses Info from the console"
    );
    assert_eq!(
        console.agg_len(),
        1,
        "aggregation ignores the threshold (the final summary stays visible)"
    );
    console.emit_diag(&gfx_diag(), 1);
    assert_eq!(console.recent_snapshot().len(), 1);
    assert!(console.recent_snapshot()[0].contains("s66 pc6028"));
    let summary = console.summary_lines();
    assert_eq!(
        summary.len(),
        1,
        "the summary respects the quiet threshold too (Info suppressed)"
    );
    assert!(summary[0].contains("gfx"), "{summary:?}");
}

#[test]
fn normal_level_summary_keeps_everything() {
    let mut console = Console::new(ConsoleOptions {
        color: false,
        min: MinLevel::Normal,
        live: false,
        recent_cap: 0,
        file: None,
    });
    console.emit_diag(&gfx_diag(), 2);
    console.emit_diag(
        &Diag::info("table.fallback", Boundary::Table).with_detail("abi"),
        1,
    );
    let summary = console.summary_lines();
    assert_eq!(
        summary.len(),
        2,
        "the default (info) summary keeps level info"
    );
    assert!(
        summary[0].contains("x2"),
        "descending by frequency: {summary:?}"
    );
}

#[test]
fn live_console_writes_bytes_and_jsonl() {
    let shared = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
    struct Shared(Arc<Mutex<Vec<u8>>>);
    impl Write for Shared {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut console = Console::with_writer(
        ConsoleOptions {
            color: false,
            min: MinLevel::Normal,
            live: true,
            recent_cap: 0,
            file: None,
        },
        Box::new(Shared(shared.clone())),
    );
    console.emit_diag(&gfx_diag(), 1);
    console.emit_host(
        HostLevel::Warn,
        "host",
        "wgpu startup failed; falling back to soft backend",
    );
    let text = String::from_utf8(shared.lock().unwrap().clone()).unwrap();
    let mut lines = text.lines();
    let first = lines.next().unwrap();
    assert!(
        first.starts_with("[   +0.000s] UNIMP [gfx] gfx.imageop.unsupported @ s66 pc6028"),
        "{first}"
    );
    let second = lines.next().unwrap();
    assert_eq!(
        second,
        "[   +0.000s] WARN  [host] wgpu startup failed; falling back to soft backend"
    );
    assert!(lines.next().is_none());
}

#[test]
fn jsonl_file_writes_diag_and_log_lines() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("yu-log-test-{}.jsonl", std::process::id()));
    let file = JsonlFile::create(&path).unwrap();
    file.write_diag(&gfx_diag());
    file.write_log_line("info", "host", "data.ypf mounted");

    file.flush();
    let text = std::fs::read_to_string(&path).unwrap();
    let mut lines = text.lines();
    let diag_line = lines.next().unwrap();
    assert!(
        diag_line.starts_with("{\"sub\":\"diag\",\"code\":\"gfx."),
        "{diag_line}"
    );
    let back = Diag::from_json_line(diag_line).unwrap();
    assert_eq!(
        back,
        gfx_diag(),
        "sub prefix does not affect Diag round-trips"
    );
    let log_line = lines.next().unwrap();
    assert_eq!(
        log_line,
        "{\"sub\":\"log\",\"level\":\"info\",\"target\":\"host\",\"file\":null,\"line\":null,\"message\":\"data.ypf mounted\"}"
    );
    drop(file);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn jsonl_respects_min_level_for_verbose() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("yu-log-test-gate-{}.jsonl", std::process::id()));
    let file = JsonlFile::create(&path).unwrap();
    let mut console = Console::new(ConsoleOptions {
        color: false,
        min: MinLevel::Normal,
        live: false,
        recent_cap: 0,
        file: Some(file.clone()),
    });
    let verbose = Diag::new("rt.product.trace", Severity::Verbose, Boundary::Script)
        .with_detail("PRODUCT[COM=3]");
    console.emit_diag(&verbose, 1);
    console.emit_host(HostLevel::Verbose, "host", "frame 60 sample");

    console.emit_facade_console_only(
        yu_log::facade::FacadeLevel::Warn,
        "fontdb",
        "already written by facade",
    );
    console.flush();
    file.flush();
    assert!(
        std::fs::read_to_string(&path).unwrap().is_empty(),
        "verbose Diag/host lines must not land in JSONL"
    );
    assert_eq!(
        console.agg_len(),
        1,
        "aggregation still counts; the verbose level shows the details"
    );
    let recoverable =
        Diag::recoverable("sv.path.escape", Boundary::Data).with_detail("outside root");
    console.emit_diag(&recoverable, 1);
    console.flush();
    file.flush();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("sv.path.escape"), "{text}");
    assert!(!text.contains("rt.product.trace"), "{text}");
    drop(file);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn at_list_display_caps_and_folds() {
    let at: Vec<String> = (0..10).map(|i| format!("s{i} pc1")).collect();
    assert_eq!(
        at_list_display(&at, 0),
        "s0 pc1,s1 pc1,s2 pc1,s3 pc1,s4 pc1,s5 pc1,s6 pc1,s7 pc1,+2"
    );
    assert_eq!(at_list_display(&["a".to_string()], 3), "a,+3");
}
