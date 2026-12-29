#![allow(clippy::unwrap_used)]

use euphoria_linux::dialog::DialogModel;
use euphoria_linux::dialog::button_rects;
use euphoria_linux::dialog::hit_test_rect;
use euphoria_linux::dialog::wrap_text;
use yu_vm::dialog::DialogButtons;
use yu_vm::dialog::DialogIcon;
use yu_vm::dialog::DialogRequest;

fn encode(text: &str) -> Vec<u8> {
    yu_format::codec::encode(text, b"test-dialog").unwrap()
}

fn request(buttons: DialogButtons, default_button: u8, input: bool) -> DialogRequest {
    DialogRequest {
        id: 7,
        task: "task".to_string(),
        caption: encode("Caption"),
        text: encode("Body line one\nBody line two"),
        buttons,
        default_button,
        icon: DialogIcon::Information,
        input,
        input_limit: 0,
        default_input: encode("init"),
        let_target: None,
        letstr_target: None,
        ignored_params: Vec::new(),
    }
}

fn fixed_measure(ch: char) -> u32 {
    if ch == ' ' {
        5
    } else if ch.is_ascii() {
        10
    } else {
        20
    }
}

#[test]
fn button_ordinals_defaults_and_cancel_mapping() {
    let m_ok = DialogModel::from_request(&request(DialogButtons::Ok, 0, false), None, 400, &fixed_measure);
    assert_eq!(m_ok.buttons.len(), 1);
    assert_eq!(m_ok.default_button, 1);
    assert_eq!(m_ok.cancel_button, 1);
    assert_eq!(m_ok.outcome().button, 1);

    let m_oc = DialogModel::from_request(&request(DialogButtons::OkCancel, 1, false), None, 400, &fixed_measure);
    assert_eq!(
        m_oc.buttons.iter().map(|b| b.label.as_str()).collect::<Vec<_>>(),
        ["OK", "Cancel"]
    );
    assert_eq!(m_oc.cancel_outcome().button, 2);
    assert_eq!(m_oc.close_outcome().button, 2);
    assert_eq!(m_oc.outcome().button, 1);

    let m_yn = DialogModel::from_request(&request(DialogButtons::YesNo, 2, false), None, 400, &fixed_measure);
    assert_eq!(m_yn.selected, 1);
    assert_eq!(m_yn.outcome().button, 2);
    assert_eq!(m_yn.cancel_outcome().button, 2);

    let m_ync = DialogModel::from_request(
        &request(DialogButtons::YesNoCancel, 9, false),
        None,
        400,
        &fixed_measure,
    );
    assert_eq!(m_ync.default_button, 3);
    assert_eq!(m_ync.cancel_button, 3);
    m_ync_select_prev(&m_ync);
}

fn m_ync_select_prev(m: &DialogModel) {
    let mut m = m.clone();
    assert_eq!(m.outcome().button, 3);
    m.select_prev();
    assert_eq!(m.outcome().button, 2);
    m.select_prev();
    assert_eq!(m.outcome().button, 1);
    m.select_prev();
    assert_eq!(m.outcome().button, 3);
    m.select_next();
    assert_eq!(m.outcome().button, 1);
}

#[test]
fn text_input_editing_respects_char_limit_and_utf8_boundaries() {
    let mut req = request(DialogButtons::Ok, 1, true);
    req.input_limit = 6;
    let mut m = DialogModel::from_request(&req, None, 400, &fixed_measure);
    assert_eq!(m.input_text, "init");
    assert_eq!(m.cursor, 4);
    m.move_left();
    assert_eq!(m.cursor, 3);
    m.insert_text("a\nb");
    assert_eq!(m.input_text, "iniabt");
    assert_eq!(m.input_text.chars().count(), 6);
    m.insert_text("c");
    assert_eq!(m.input_text, "iniabt");

    m.input_text.clear();
    m.cursor = 0;
    req.input_limit = 4;
    let mut m2 = DialogModel::from_request(
        &{
            let mut r2 = request(DialogButtons::Ok, 1, true);
            r2.input_limit = 4;
            r2.default_input = Vec::new();
            r2
        },
        None,
        400,
        &fixed_measure,
    );
    m2.insert_text("日本語です");
    assert_eq!(m2.input_text, "日本語で");
    assert_eq!(m2.input_text.chars().count(), 4);

    m2.set_preedit("かな".to_string());
    assert_eq!(m2.preedit, "かな");
    m2.move_home();
    assert_eq!(m2.cursor, 0);
    m2.move_right();
    assert_eq!(m2.cursor, "日".len());
    m2.move_left();
    assert_eq!(m2.cursor, 0);
    m2.delete_forward();
    assert_eq!(m2.input_text, "本語で");
    m2.move_end();
    assert_eq!(m2.cursor, m2.input_text.len());
    m2.backspace();
    assert_eq!(m2.input_text, "本語");

    m2.move_end();
    m2.set_preedit("未確定".to_string());
    m2.insert_text("中");
    assert!(m2.preedit.is_empty());
    assert_eq!(m2.input_text.chars().count(), 3);
    assert_eq!(m2.input_text, "本語中");
    m2.insert_text("多超");
    assert_eq!(m2.input_text, "本語中多");
    assert_eq!(m2.input_text.chars().count(), 4);
    let outcome = m2.outcome();
    assert_eq!(outcome.text.as_deref(), Some(m2.input_text.as_str()));
    assert_eq!(outcome.button, 1);
}

#[test]
fn non_input_model_ignores_text_mutations() {
    let req = request(DialogButtons::OkCancel, 1, false);
    let mut m = DialogModel::from_request(&req, None, 400, &fixed_measure);
    m.insert_text("xyz");
    m.backspace();
    assert_eq!(m.input_text, "init");
    assert_eq!(m.outcome().text, None);
}

#[test]
fn wrap_text_preserves_words_and_wraps_cjk_by_width() {
    let wrapped = wrap_text("hello world foo", 80, &fixed_measure);
    for line in &wrapped {
        assert!(line.chars().map(fixed_measure).sum::<u32>() <= 80);
    }
    let joined = wrapped.join(" ");
    assert!(joined.contains("hello"));
    assert!(joined.contains("world"));
    assert!(joined.contains("foo"));

    let cjk = wrap_text("日本語の文字列を折り返す", 60, &fixed_measure);
    assert!(cjk.len() >= 2);
    for line in &cjk {
        assert!(line.chars().map(fixed_measure).sum::<u32>() <= 60);
    }
    assert_eq!(cjk.concat(), "日本語の文字列を折り返す");

    let explicit = wrap_text("first\n\nthird", 400, &fixed_measure);
    assert_eq!(explicit, vec!["first", "", "third"]);

    let narrow = wrap_text("ab", 1, &fixed_measure);
    assert_eq!(narrow.len(), 2);
}

#[test]
fn button_rects_and_hit_test() {
    let rects = button_rects(560, 240, 3, 20, 12, 36);
    assert_eq!(rects.len(), 3);
    assert!(rects[0].0 >= 20);
    assert!(rects[2].0 + rects[2].2 <= 560 - 20);
    assert!(rects[0].0 + rects[0].2 <= rects[1].0);
    assert_eq!(
        hit_test_rect(&rects, rects[1].0 as f64 + 5.0, rects[1].1 as f64 + 5.0),
        Some(1)
    );
    assert_eq!(hit_test_rect(&rects, 0.0, 0.0), None);
}
