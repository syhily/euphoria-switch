#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::sync::Mutex;

use euphoria_switch::dialogs::DialogPlan;
use euphoria_switch::dialogs::KeyboardProvider;
use euphoria_switch::dialogs::PendingDialogView;
use euphoria_switch::dialogs::build_answer;
use euphoria_switch::dialogs::cancel_button;
use euphoria_switch::dialogs::decide_dialog_answer;
use euphoria_switch::dialogs::non_input_answer;
use euphoria_switch::dialogs::swkbd_max_chars;
use euphoria_switch::dialogs::truncate_to_char_limit;
use euphoria_switch::exception_kind_label;
use euphoria_switch::input::ButtonAction;
use euphoria_switch::input::UiFlags;
use euphoria_switch::input::button_actions;

#[test]
fn dialog_buttons_and_text_limits_respect_vm_contracts() {
    assert_eq!(cancel_button(1, 1), 1);
    assert_eq!(cancel_button(5, 1), 1);
    assert_eq!(cancel_button(1, 2), 2);
    assert_eq!(cancel_button(1, 3), 3);
    assert_eq!(non_input_answer(2, 1), 1);
    assert_eq!(non_input_answer(2, 99), 2);
    assert_eq!(non_input_answer(0, 0), 1);

    assert_eq!(swkbd_max_chars(0), 64);
    assert_eq!(swkbd_max_chars(16), 16);
    assert_eq!(swkbd_max_chars(100_000), 500);

    assert_eq!(truncate_to_char_limit("あいうえお", 3), "あいう");
    assert_eq!(truncate_to_char_limit("aあ🙂b", 3), "aあ🙂");
    assert_eq!(truncate_to_char_limit("abc", 0), "abc", "limit 0 means unlimited");
    assert_eq!(truncate_to_char_limit("abc", 10), "abc");

    let ok = build_answer(true, 2, 1, Some("テストabc"));
    assert_eq!(ok.button, 1);
    let encoded = ok.text.as_ref().unwrap();
    assert_eq!(yu_format::codec::decode(encoded, b"test").unwrap(), "テストabc");

    let cancel = build_answer(true, 3, 1, None);
    assert_eq!(
        cancel,
        DialogPlan {
            button: 3,
            text: Some(Vec::new())
        }
    );

    let unmappable = build_answer(true, 1, 1, Some("确认"));
    assert_eq!(
        unmappable.text.as_deref(),
        Some(yu_format::codec::encode_lossy("确认").as_slice())
    );
}

type PromptCall = (String, String, String, u32);

struct RecordingKeyboard {
    result: Option<String>,
    calls: Arc<Mutex<Vec<PromptCall>>>,
}

impl KeyboardProvider for RecordingKeyboard {
    fn prompt_text(&mut self, header: &str, guide: &str, initial: &str, max_chars: u32) -> Option<String> {
        self.calls
            .lock()
            .unwrap()
            .push((header.to_string(), guide.to_string(), initial.to_string(), max_chars));
        self.result.clone()
    }
}

#[test]
fn decide_dialog_answer_non_input_never_invokes_keyboard() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut kb = RecordingKeyboard {
        result: Some("SHOULD NOT BE USED".to_string()),
        calls: calls.clone(),
    };
    let view = PendingDialogView {
        caption: b"Title",
        text: b"Message body",
        default_input: b"",
        buttons_count: 2,
        default_button: 1,
        input: false,
        input_limit: 0,
    };
    let (button, text) = decide_dialog_answer(view, None, &mut kb);
    assert_eq!((button, text), (1, None));
    assert!(calls.lock().unwrap().is_empty(), "non-input dialog must not open swkbd");

    let mut kb2 = RecordingKeyboard {
        result: Some("anything".to_string()),
        calls: Arc::new(Mutex::new(Vec::new())),
    };
    let mut cancel_view = view;
    cancel_view.default_button = 2;
    let (button2, _) = decide_dialog_answer(cancel_view, None, &mut kb2);
    assert_eq!(button2, 2);
}

#[test]
fn decide_dialog_answer_input_encodes_codec_truncates_and_handles_cancel() {
    let default_bytes = yu_format::codec::encode("初期値", b"seed").unwrap();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut kb = RecordingKeyboard {
        result: Some("新しい名前XYZ".to_string()),
        calls: calls.clone(),
    };
    let view = PendingDialogView {
        caption: b"Name",
        text: b"Enter name",
        default_input: &default_bytes,
        buttons_count: 2,
        default_button: 1,
        input: true,
        input_limit: 4,
    };
    let (button, text) = decide_dialog_answer(view, None, &mut kb);
    assert_eq!(button, 1);
    let bytes = text.unwrap();
    assert_eq!(
        yu_format::codec::decode(&bytes, b"out").unwrap(),
        "新しい名前".chars().take(4).collect::<String>()
    );
    {
        let log = calls.lock().unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].0, "Name");
        assert!(log[0].1.contains("Name") && log[0].1.contains("Enter name"));
        assert_eq!(log[0].2, "初期値");
        assert_eq!(log[0].3, 4);
    }

    let mut cancel_kb = RecordingKeyboard {
        result: None,
        calls: Arc::new(Mutex::new(Vec::new())),
    };
    let (cancel_button, cancel_text) = decide_dialog_answer(view, None, &mut cancel_kb);
    assert_eq!(cancel_button, 2);
    assert_eq!(
        cancel_text
            .as_deref()
            .and_then(|b| yu_format::codec::decode(b, b"test").ok())
            .as_deref(),
        Some("初期値"),
        "cancel preserves default_input so cancelling never clears the bound string variable"
    );
}

#[test]
fn title_screen_host_actions_only_route_config_in_title_base() {
    for base in [
        Some(yu_vm::screen_state::ScreenKind::Title),
        Some(yu_vm::screen_state::ScreenKind::GameMain),
    ] {
        let title = base == Some(yu_vm::screen_state::ScreenKind::Title);
        let plus = button_actions(
            18,
            true,
            UiFlags {
                base_screen: base,
                ..UiFlags::default()
            },
            false,
            false,
            title,
        );
        assert_eq!(
            plus.actions[0],
            Some(ButtonAction::TriggerButton(if title {
                b"ES.TITLE.BTN.CONFIG".as_slice()
            } else {
                b"ES.GAMEMAIN.BTN.MENU".as_slice()
            }))
        );
        for code in [16u8, 17, 19, 20] {
            let out = button_actions(
                code,
                true,
                UiFlags {
                    base_screen: base,
                    ..UiFlags::default()
                },
                false,
                false,
                title,
            );
            if title {
                assert_eq!(out.actions, [None, None, None]);
            } else {
                assert!(matches!(out.actions[0], Some(ButtonAction::TriggerButton(_))));
            }
        }
    }
}

#[test]
fn exception_kind_labels_match_libnx_thread_exception_desc() {
    assert_eq!(exception_kind_label(0x100), "instruction_abort");
    assert_eq!(exception_kind_label(0x101), "other");
    assert_eq!(exception_kind_label(0x102), "misaligned_pc");
    assert_eq!(exception_kind_label(0x103), "misaligned_sp");
    assert_eq!(exception_kind_label(0x104), "trap");
    assert_eq!(exception_kind_label(0x106), "serror");
    assert_eq!(exception_kind_label(0x301), "bad_svc");
    assert_eq!(exception_kind_label(0x999), "unknown");
}

#[test]
fn button_actions_exhaustive_input_domain_never_opens_over_open_screen() {
    let screens = [
        None,
        Some(yu_vm::screen_state::ScreenKind::Menu),
        Some(yu_vm::screen_state::ScreenKind::Config),
        Some(yu_vm::screen_state::ScreenKind::FontSelect),
        Some(yu_vm::screen_state::ScreenKind::Save),
        Some(yu_vm::screen_state::ScreenKind::Load),
        Some(yu_vm::screen_state::ScreenKind::QuickSave),
        Some(yu_vm::screen_state::ScreenKind::QuickLoad),
    ];
    for code in 0u8..=255 {
        for base in [
            Some(yu_vm::screen_state::ScreenKind::Title),
            Some(yu_vm::screen_state::ScreenKind::GameMain),
        ] {
            let title = base == Some(yu_vm::screen_state::ScreenKind::Title);
            for screen in screens {
                let ui = UiFlags {
                    base_screen: base,
                    screen,
                    config_visible: screen == Some(yu_vm::screen_state::ScreenKind::Config),
                    quick_load_dialog: screen == Some(yu_vm::screen_state::ScreenKind::QuickLoad),
                    quick_save_dialog: screen == Some(yu_vm::screen_state::ScreenKind::QuickSave),
                    prev_select_dialog: screen == Some(yu_vm::screen_state::ScreenKind::PrevSelect),
                    help_visible: false,
                };
                for pressed in [false, true] {
                    for cancel_pending in [false, true] {
                        let out = button_actions(code, pressed, ui, cancel_pending, false, title);
                        assert_eq!(out.actions.len(), 3);
                        if screen.is_some() && pressed {
                            for action in out.iter() {
                                match action {
                                    ButtonAction::TriggerButton(label) => {
                                        let is_self_confirm = matches!(
                                            (screen, code),
                                            (Some(yu_vm::screen_state::ScreenKind::QuickSave), 19)
                                                | (Some(yu_vm::screen_state::ScreenKind::QuickLoad), 20)
                                        );
                                        assert!(
                                            is_self_confirm || !label.starts_with(b"ES.GAMEMAIN.BTN."),
                                            "no gameplay button over open {screen:?}"
                                        );
                                    }
                                    ButtonAction::PulseInput(_) => panic!("no pulse shortcut over open {screen:?}"),
                                    ButtonAction::SetInput(_, _) => {}
                                }
                            }
                        }
                        if title && code != 18 && pressed {
                            for action in out.iter() {
                                if let ButtonAction::TriggerButton(label) = action {
                                    assert!(
                                        !label.starts_with(b"ES.GAMEMAIN.BTN."),
                                        "title never fires gameplay buttons"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
