use yu_engine::host_ui::*;
use yu_engine::json::Value;
use yu_format::json;
use yu_vm::dialog::{DialogButtons, DialogIcon, DialogRequest};

fn cp932(text: &str) -> Vec<u8> {
    yu_format::Codec::Cp932
        .encode(text, &[])
        .expect("the test text must be encodable")
}

fn input_request() -> DialogRequest {
    DialogRequest {
        id: 7,
        task: "es_Scenario".to_string(),
        caption: cp932("名前"),
        text: cp932("名前を入力してください"),
        buttons: DialogButtons::Ok,
        default_button: 1,
        icon: DialogIcon::None,
        input: true,
        input_limit: 0,
        default_input: cp932("彼女のクラブはあのクラブ"),
        let_target: None,
        letstr_target: None,
        ignored_params: Vec::new(),
        codec: yu_format::Codec::Cp932,
    }
}

fn yes_no_request() -> DialogRequest {
    DialogRequest {
        id: 8,
        task: "es.IDSubTask".to_string(),
        caption: cp932("確認"),
        text: cp932("終了しますか?"),
        buttons: DialogButtons::YesNo,
        default_button: 1,
        icon: DialogIcon::Question,
        input: false,
        input_limit: 0,
        default_input: Vec::new(),
        let_target: None,
        letstr_target: None,
        ignored_params: Vec::new(),
        codec: yu_format::Codec::Cp932,
    }
}

#[test]
fn host_dialog_maps_display_text_and_semantics() {
    let dialog = HostDialog::from_request(&input_request());
    assert_eq!(dialog.id, 7);
    assert_eq!(dialog.task, "es_Scenario");
    assert_eq!(dialog.caption, "名前");
    assert_eq!(dialog.text, "名前を入力してください");
    assert_eq!(dialog.default_input, "彼女のクラブはあのクラブ");
    assert!(dialog.input);
    assert_eq!(dialog.buttons, DialogButtons::Ok);
    assert_eq!(dialog.button_role(1), "ok");
    assert_eq!(
        dialog.button_role(2),
        "",
        "an OK-style dialog has no second button"
    );
}

#[test]
fn host_dialogs_json_has_stable_contract() {
    let dialogs = vec![
        HostDialog::from_request(&input_request()),
        HostDialog::from_request(&yes_no_request()),
    ];
    let text = dialogs_json(&dialogs);
    let value = json::parse(&text).expect("must be valid JSON");
    assert_eq!(value.get("protocol").and_then(Value::as_u64), Some(1));
    let list = value
        .get("dialogs")
        .and_then(Value::as_array)
        .expect("the dialogs array");
    assert_eq!(list.len(), 2);

    let input = &list[0];
    assert_eq!(input.get("id").and_then(Value::as_u64), Some(7));
    assert_eq!(
        input.get("source").and_then(Value::as_str),
        Some("script"),
        "a script DIALOG must be marked source=script"
    );
    assert_eq!(input.get("caption").and_then(Value::as_str), Some("名前"));
    assert_eq!(input.get("input").and_then(Value::as_bool), Some(true));
    assert_eq!(
        input.get("default_input").and_then(Value::as_str),
        Some("彼女のクラブはあのクラブ")
    );
    let buttons = input
        .get("buttons")
        .and_then(Value::as_array)
        .expect("the buttons array");
    assert_eq!(buttons.len(), 1);
    assert_eq!(buttons[0].as_str(), Some("ok"));

    let yes_no = &list[1];
    assert_eq!(yes_no.get("icon").and_then(Value::as_str), Some("question"));
    let buttons = yes_no
        .get("buttons")
        .and_then(Value::as_array)
        .expect("the buttons array");
    let roles: Vec<&str> = buttons.iter().filter_map(Value::as_str).collect();
    assert_eq!(
        roles,
        vec!["yes", "no"],
        "button roles follow 1-based order"
    );
    assert_eq!(yes_no.get("input").and_then(Value::as_bool), Some(false));
}

fn fatal_diag() -> yu_diag::Diag {
    yu_diag::Diag::fatal("rt.expr.div_zero", yu_diag::Boundary::Script)
        .with_detail("integer division by 0")
        .at(yu_diag::Loc::script(
            "es_Scenario",
            Some("SHOW".to_string()),
            321,
            Some("LET".to_string()),
        ))
}

#[test]
fn alert_severity_maps_only_user_visible_diags() {
    assert_eq!(
        AlertSeverity::from_diag(yu_diag::Severity::Fatal),
        Some(AlertSeverity::Fatal)
    );
    assert_eq!(
        AlertSeverity::from_diag(yu_diag::Severity::Recoverable),
        None,
        "warnings go to the log/diagnostic panel only, never to the user"
    );
    assert_eq!(
        AlertSeverity::from_diag(yu_diag::Severity::Unimplemented),
        None,
        "not-implemented notices go to the diagnostic panel only"
    );
    assert_eq!(AlertSeverity::from_diag(yu_diag::Severity::Info), None);
    assert!(AlertSeverity::Fatal.is_modal());
    assert!(!AlertSeverity::Warning.is_modal());
}

#[test]
fn diag_alert_dedupes_and_dismiss_removes() {
    let mut queue = HostAlertQueue::new();
    let diag = fatal_diag();
    let id = queue.ingest_diag(&diag);
    assert!(id > 0);
    assert_eq!(queue.len(), 1);
    assert_eq!(
        queue.ingest_diag(&diag),
        0,
        "the same diagnostic must not pop twice"
    );
    assert_eq!(queue.alerts()[0].severity, AlertSeverity::Fatal);
    assert_eq!(queue.alerts()[0].source, "engine");
    assert_eq!(queue.alerts()[0].location, "es_Scenario:SHOW@321 (LET)");
    assert!(queue.alerts()[0].detail.contains("code: rt.expr.div_zero"));
    assert!(!queue.alerts()[0].detail.contains("cause["));

    assert!(queue.dismiss(id));
    assert!(queue.is_empty());
    assert!(
        !queue.dismiss(id),
        "a repeated dismiss must fail explicitly"
    );
}

#[test]
fn unimplemented_diag_stays_out_of_alert_queue() {
    let mut queue = HostAlertQueue::new();
    let diag = yu_diag::Diag::unimplemented("rt.cmd.unimplemented", yu_diag::Boundary::Script)
        .with_detail("CMD 9999");
    assert_eq!(queue.ingest_diag(&diag), 0);
    assert!(queue.is_empty());
}

#[test]
fn panic_and_boot_alerts_are_always_new() {
    let mut queue = HostAlertQueue::new();
    let first = queue.push_panic("boom", "src/lib.rs:1:1", "backtrace");
    let second = queue.push_panic("boom", "src/lib.rs:1:1", "backtrace");
    assert_ne!(
        first, second,
        "two panics must each be individually acknowledged"
    );
    assert_eq!(queue.alerts().len(), 2);
    let boot = queue.push_boot_error("data.ypf does not exist");
    assert_eq!(queue.alerts()[2].severity, AlertSeverity::Error);
    assert_eq!(queue.alerts()[2].source, "boot");
    assert!(queue.dismiss(boot));
}

#[test]
fn script_errors_dedupe_by_text() {
    let mut queue = HostAlertQueue::new();
    assert!(queue.ingest_script_error("text internal error") > 0);
    assert_eq!(queue.ingest_script_error("text internal error"), 0);
    assert_eq!(queue.alerts()[0].severity, AlertSeverity::Error);
    assert_eq!(queue.alerts()[0].code, "script.error");
}

#[test]
fn host_alerts_are_presented_as_dialogs() {
    let mut queue = HostAlertQueue::new();
    let id = queue.push_panic("a\"b\\c\n", "es@1", "line1\nline2");
    assert!(id > 0);
    let dialogs = queue.dialogs();
    assert_eq!(dialogs.len(), 1);
    let dialog = &dialogs[0];
    assert_eq!(dialog.source, HostDialogSource::Host);
    assert_eq!(dialog.id, HOST_DIALOG_ID_BASE);
    assert_eq!(dialog.caption, "Kernel panic");
    assert_eq!(dialog.buttons, DialogButtons::Ok);
    assert_eq!(dialog.icon, DialogIcon::Error);
    assert!(!dialog.input);
    assert!(
        dialog.text.contains("line1\nline2"),
        "diagnostic details must be merged into the body: {}",
        dialog.text
    );

    let text = dialogs_json(&dialogs);
    let value = json::parse(&text).expect("must be valid JSON");
    let list = value
        .get("dialogs")
        .and_then(Value::as_array)
        .expect("the dialogs array");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].get("source").and_then(Value::as_str), Some("host"));
    assert_eq!(
        list[0].get("id").and_then(Value::as_u64),
        Some(HOST_DIALOG_ID_BASE)
    );
    assert_eq!(
        list[0].get("text").and_then(Value::as_str),
        Some(dialog.text.as_str()),
        "escaping must round-trip"
    );
    assert_eq!(
        list[0].get("caption").and_then(Value::as_str),
        Some("Kernel panic")
    );

    assert!(
        !queue.dismiss_dialog(7),
        "VM IDs cannot be consumed by host messages"
    );
    assert!(queue.dismiss_dialog(HOST_DIALOG_ID_BASE));
    assert!(queue.dialogs().is_empty());
}

#[test]
fn recoverable_diags_stay_out_of_user_visible_alerts() {
    let mut queue = HostAlertQueue::new();
    for index in 0..(MAX_ALERTS + 4) {
        let diag = yu_diag::Diag::recoverable("gfx.texture.missing", yu_diag::Boundary::Domain)
            .with_detail(format!("layer {index}"));
        assert_eq!(
            queue.ingest_diag(&diag),
            0,
            "warnings must not enter the modal queue"
        );
    }
    assert!(queue.is_empty(), "warnings produce no user-visible prompt");
    assert!(
        queue.dialogs().is_empty(),
        "warnings must not appear in the DIALOG snapshot"
    );
}

#[test]
fn dialogs_json_escapes_and_handles_empty() {
    assert_eq!(dialogs_json(&[]), r#"{"dialogs":[],"protocol":1}"#);

    let mut request = yes_no_request();
    request.text = cp932("a\"b\\c\n");
    let text = dialogs_json(&[HostDialog::from_request(&request)]);
    assert!(
        text.contains(r#""text":"a\"b\\c\n""#),
        "quotes/backslashes/newlines must be escaped: {text}"
    );
    let value = json::parse(&text).expect("still valid JSON after escaping");
    assert_eq!(
        value
            .get("dialogs")
            .and_then(Value::as_array)
            .and_then(|list| list.first())
            .and_then(|dialog| dialog.get("text"))
            .and_then(Value::as_str),
        Some("a\"b\\c\n"),
        "escaping must round-trip"
    );
}

#[test]
fn boot_progress_json_has_stable_contract() {
    report_boot_progress("mount", "mounting game data…");
    let value = json::parse(&boot_progress_json()).expect("valid JSON");
    assert_eq!(value.get("active").and_then(Value::as_bool), Some(true));
    assert_eq!(value.get("stage").and_then(Value::as_str), Some("mount"));
    assert_eq!(
        value.get("detail").and_then(Value::as_str),
        Some("mounting game data…")
    );

    finish_boot_progress();
    let value = json::parse(&boot_progress_json()).expect("valid JSON");
    assert_eq!(value.get("active").and_then(Value::as_bool), Some(false));
    assert_eq!(value.get("stage").and_then(Value::as_str), Some("ready"));
}
