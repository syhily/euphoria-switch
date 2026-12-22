#![allow(clippy::unwrap_used)]

use euphoria_switch::input::ButtonAction;
use euphoria_switch::input::CODE_AUTO;
use euphoria_switch::input::CODE_BACKLOG;
use euphoria_switch::input::CODE_ENTER;
use euphoria_switch::input::CODE_PREV_SELECT;
use euphoria_switch::input::CODE_QUICK_LOAD;
use euphoria_switch::input::CODE_QUICK_SAVE;
use euphoria_switch::input::CODE_SKIP;
use euphoria_switch::input::HostAction;
use euphoria_switch::input::UiFlags;
use euphoria_switch::input::button_actions;
use euphoria_switch::input::button_names;
use euphoria_switch::input::host_action;
use euphoria_switch::input::pad_button_code;
use euphoria_switch::input::pulse_button_name;
use euphoria_switch::input::right_stick_x_direction;

#[test]
fn new_pad_slots_map_to_expected_codes() {
    assert_eq!(pad_button_code(7), CODE_BACKLOG);
    assert_eq!(pad_button_code(8), CODE_AUTO);
    assert_eq!(pad_button_code(15), CODE_QUICK_LOAD);
    assert_eq!(pad_button_code(16), CODE_SKIP);
    assert_eq!(pad_button_code(5), 0);
    assert_eq!(host_action(CODE_QUICK_LOAD), Some(HostAction::QuickLoad));
    assert_eq!(host_action(CODE_QUICK_SAVE), Some(HostAction::QuickSave));
    assert_eq!(HostAction::QuickLoad.label(), b"ES.GAMEMAIN.BTN.QLOAD.ON");
}

#[test]
fn legacy_pad_slots_keep_their_codes() {
    assert_eq!(pad_button_code(0), 1);
    assert_eq!(pad_button_code(1), 2);
    assert_eq!(pad_button_code(4), 6);
    assert_eq!(pad_button_code(6), 18);
    assert_eq!(pad_button_code(9), 15);
    assert_eq!(pad_button_code(10), 19);
    for slot in [5, 17, 255] {
        assert_eq!(pad_button_code(slot), 0);
    }
}

#[test]
fn pulse_codes_map_to_native_hotkeys() {
    assert_eq!(pulse_button_name(CODE_AUTO), Some("KEY_A"));
    assert_eq!(pulse_button_name(CODE_BACKLOG), Some("KEY_BS"));
    assert_eq!(pulse_button_name(CODE_SKIP), Some("KEY_N"));
    assert_eq!(pulse_button_name(CODE_ENTER), Some("KEY_ENTER"));
    assert_eq!(pulse_button_name(CODE_PREV_SELECT), None);
    assert_eq!(pulse_button_name(15), None);
    assert_eq!(button_names(15), &["KEY_CTRL"]);
}

#[test]
fn right_stick_horizontal_requires_dominant_axis_and_deadzone() {
    assert_eq!(right_stick_x_direction(0.0, -0.8), -1);
    assert_eq!(right_stick_x_direction(0.0, 0.8), 1);
    assert_eq!(right_stick_x_direction(0.0, -0.5), 0);
    assert_eq!(right_stick_x_direction(0.0, 0.5), 0);
    assert_eq!(right_stick_x_direction(0.9, -0.7), 0);
    assert_eq!(right_stick_x_direction(-0.9, 0.7), 0);
    assert_eq!(right_stick_x_direction(0.3, 0.8), 1);
}

#[test]
fn pulse_actions_fire_only_on_press() {
    for code in [CODE_AUTO, CODE_BACKLOG, CODE_SKIP, CODE_ENTER] {
        let down = button_actions(code, true, UiFlags::default(), false, false, false);
        assert!(matches!(down.actions[0], Some(ButtonAction::PulseInput(_))));
        let up = button_actions(code, false, UiFlags::default(), false, false, false);
        assert_eq!(up.actions, [None, None, None]);
    }
}

#[test]
fn quick_load_second_press_confirms_dialog() {
    let first = button_actions(CODE_QUICK_LOAD, true, UiFlags::default(), false, false, false);
    assert_eq!(
        first.actions[0],
        Some(ButtonAction::ActivateTaskLabel {
            task: "es.IDBtnTask",
            label: b"ES.GAMEMAIN.BTN.QLOAD.ON"
        })
    );
    let ui = UiFlags {
        quick_load_dialog: true,
        ..UiFlags::default()
    };
    let second = button_actions(CODE_QUICK_LOAD, true, ui, false, false, false);
    assert_eq!(
        second.actions[0],
        Some(ButtonAction::ActivateLabel(b"ES.QLOADCONF.BTN.YES.ON"))
    );
    assert_eq!(
        button_actions(CODE_QUICK_LOAD, false, ui, false, false, false).actions,
        [None, None, None]
    );
}

#[test]
fn prev_select_pulses_and_confirms_without_holding() {
    let first = button_actions(CODE_PREV_SELECT, true, UiFlags::default(), false, false, false);
    assert_eq!(first.actions[0], Some(ButtonAction::PulseInput("KEY_P")));
    let ui = UiFlags {
        prev_select_dialog: true,
        ..UiFlags::default()
    };
    let second = button_actions(CODE_PREV_SELECT, true, ui, false, false, false);
    assert_eq!(
        second.actions[0],
        Some(ButtonAction::ActivateLabel(b"ES.PREVSELCONF.BTN.YES.ON"))
    );
    assert_eq!(
        button_actions(CODE_PREV_SELECT, false, ui, false, false, false).actions,
        [None, None, None]
    );
}

#[test]
fn help_screen_maps_b_to_backspace_until_released() {
    let ui = UiFlags {
        help_visible: true,
        ..UiFlags::default()
    };
    let down = button_actions(2, true, ui, false, false, false);
    assert_eq!(down.actions[0], Some(ButtonAction::SetInput("KEY_BS", true)));
    assert!(down.b_backspace);
    let up = button_actions(2, false, UiFlags::default(), false, down.b_backspace, false);
    assert_eq!(up.actions[0], Some(ButtonAction::SetInput("KEY_BS", false)));
    assert!(!up.b_backspace);
    let normal = button_actions(2, true, UiFlags::default(), false, false, false);
    assert_eq!(normal.actions[0], Some(ButtonAction::SetInput("MOUSE_R", true)));
}

#[test]
fn config_screen_blocks_new_shortcuts_and_keeps_b_cancel() {
    let ui = UiFlags {
        config_visible: true,
        ..UiFlags::default()
    };
    for code in [
        CODE_QUICK_LOAD,
        CODE_AUTO,
        CODE_BACKLOG,
        CODE_PREV_SELECT,
        CODE_SKIP,
        CODE_ENTER,
        18,
    ] {
        let out = button_actions(code, true, ui, false, false, false);
        assert_eq!(out.actions, [None, None, None], "code {code} must be blocked in config");
    }
    let b_press = button_actions(2, true, ui, false, false, false);
    assert_eq!(
        b_press.actions[0],
        Some(ButtonAction::ActivateTaskLabel {
            task: "es.IDBtnTask",
            label: b"ES.CONFIG.BTN.BACK.ON"
        })
    );
    let b_repeat = button_actions(2, true, ui, true, false, false);
    assert_eq!(b_repeat.actions, [None, None, None]);
    let qsave = button_actions(CODE_QUICK_SAVE, true, ui, false, false, false);
    assert!(matches!(qsave.actions[0], Some(ButtonAction::ActivateTaskLabel { .. })));
}

#[test]
fn pad_button_code_handles_full_u8_domain_without_panics() {
    for slot in 0..=255u8 {
        let code = pad_button_code(slot);
        if matches!(slot, 5 | 17..=255) {
            assert_eq!(code, 0);
        }
    }
    assert_eq!(pad_button_code(3), 17);
    assert_eq!(pad_button_code(8), CODE_AUTO);
    assert_eq!(pad_button_code(12), 8);
    assert_eq!(pad_button_code(13), 9);
    assert_eq!(pad_button_code(14), 10);
}

#[test]
fn title_screen_routes_menu_config_and_close_to_subtask() {
    let title_ui = UiFlags {
        config_visible: true,
        ..UiFlags::default()
    };
    let close_title = button_actions(2, true, title_ui, false, false, true);
    assert_eq!(
        close_title.actions[0],
        Some(ButtonAction::ActivateTaskLabel {
            task: "es.IDSubTask",
            label: b"ES.CONFIG.BTN.BACK.ON",
        })
    );

    let open_title = button_actions(18, true, UiFlags::default(), false, false, true);
    assert_eq!(
        open_title.actions[0],
        Some(ButtonAction::ActivateTaskLabel {
            task: "es.IDSubTask",
            label: b"ES.TITLE.BTN.CONFIG.ON",
        })
    );
    let open_ingame = button_actions(18, true, UiFlags::default(), false, false, false);
    assert_eq!(
        open_ingame.actions[0],
        Some(ButtonAction::ActivateTaskLabel {
            task: "es.IDBtnTask",
            label: b"ES.GAMEMAIN.BTN.MENU.ON",
        })
    );
}

#[test]
fn quick_save_confirmation_and_second_press_semantics() {
    let first = button_actions(CODE_QUICK_SAVE, true, UiFlags::default(), false, false, false);
    assert_eq!(
        first.actions[0],
        Some(ButtonAction::ActivateTaskLabel {
            task: "es.IDBtnTask",
            label: b"ES.GAMEMAIN.BTN.QSAVE.ON",
        })
    );
    let ui = UiFlags {
        quick_save_dialog: true,
        ..UiFlags::default()
    };
    let second = button_actions(CODE_QUICK_SAVE, true, ui, false, false, false);
    assert_eq!(
        second.actions[0],
        Some(ButtonAction::ActivateLabel(b"ES.QSAVE.BTN.YES.ON"))
    );
    assert_eq!(
        button_actions(CODE_QUICK_SAVE, false, ui, false, false, false).actions,
        [None, None, None]
    );
}

#[test]
fn help_mode_does_not_leak_backspace_when_settings_open_mid_press_or_on_release() {
    let help_ui = UiFlags {
        help_visible: true,
        ..UiFlags::default()
    };
    let press = button_actions(2, true, help_ui, false, false, false);
    assert_eq!(press.actions[0], Some(ButtonAction::SetInput("KEY_BS", true)));
    assert!(press.b_backspace);

    let help_closed_release = button_actions(2, false, UiFlags::default(), false, press.b_backspace, false);
    assert_eq!(
        help_closed_release.actions[0],
        Some(ButtonAction::SetInput("KEY_BS", false))
    );
    assert!(!help_closed_release.b_backspace);

    let help_closed_next_press = button_actions(
        2,
        true,
        UiFlags::default(),
        false,
        help_closed_release.b_backspace,
        false,
    );
    assert_eq!(
        help_closed_next_press.actions[0],
        Some(ButtonAction::SetInput("MOUSE_R", true))
    );
    assert!(!help_closed_next_press.b_backspace);
}

#[test]
fn config_blocks_enter_auto_backlog_and_skip_but_allows_dpad_and_mouse() {
    let ui = UiFlags {
        config_visible: true,
        ..UiFlags::default()
    };
    for code in [CODE_AUTO, CODE_BACKLOG, CODE_ENTER, CODE_SKIP, CODE_PREV_SELECT] {
        assert_eq!(
            button_actions(code, true, ui, false, false, false).actions,
            [None, None, None]
        );
    }
    for code in [1, 7, 8, 9, 10, 13, 15] {
        let down = button_actions(code, true, ui, false, false, false);
        let up = button_actions(code, false, ui, false, false, false);
        assert_eq!(down.iter().count(), up.iter().count());
        for (d, u) in down.iter().zip(up.iter()) {
            if let (ButtonAction::SetInput(nd, true), ButtonAction::SetInput(nu, false)) = (d, u) {
                assert_eq!(nd, nu);
            } else {
                panic!("press and release actions mismatch");
            }
        }
    }
    for code in [1, 7, 8, 9, 10, 13] {
        let out = button_actions(code, true, ui, false, false, false);
        assert!(out.iter().all(|a| matches!(a, ButtonAction::SetInput(_, true))));
    }
}

#[test]
fn button_outcome_iter_flattens_only_some_actions_in_order() {
    let out = button_actions(14, true, UiFlags::default(), false, false, false);
    let actions: Vec<_> = out.iter().collect();
    assert_eq!(
        actions,
        vec![
            ButtonAction::SetInput("MOUSE_R", true),
            ButtonAction::SetInput("KEY_ESC", true),
        ]
    );
    let up = button_actions(14, false, UiFlags::default(), false, false, false);
    let up_actions: Vec<_> = up.iter().collect();
    assert_eq!(up_actions.len(), 2);
}
