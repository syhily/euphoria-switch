#![allow(clippy::unwrap_used)]

use std::time::Duration;
use std::time::Instant;

use euphoria_switch::input::ButtonAction;
use euphoria_switch::input::CODE_AUTO;
use euphoria_switch::input::CODE_BACKLOG;
use euphoria_switch::input::CODE_ENTER;
use euphoria_switch::input::CODE_PREV_SELECT;
use euphoria_switch::input::CODE_QUICK_LOAD;
use euphoria_switch::input::CODE_QUICK_SAVE;
use euphoria_switch::input::HostAction;
use euphoria_switch::input::ShortcutGate;
use euphoria_switch::input::UiFlags;
use euphoria_switch::input::button_actions;
use euphoria_switch::input::button_names;
use euphoria_switch::input::host_action;
use euphoria_switch::input::pad_button_code;
use euphoria_switch::input::pulse_button_name;
use euphoria_switch::input::right_stick_x_direction;
use yu_vm::screen_state::ScreenKind;

#[test]
fn new_pad_slots_map_to_expected_codes() {
    assert_eq!(pad_button_code(7), CODE_BACKLOG, "L3 toggles the backlog");
    assert_eq!(pad_button_code(15), CODE_QUICK_LOAD);
    assert_eq!(pad_button_code(16), CODE_AUTO, "ZR toggles auto-play");
    assert_eq!(pad_button_code(24), 0, "the former skip code is unbound");
    assert_eq!(pad_button_code(5), 0);
    assert_eq!(host_action(CODE_QUICK_LOAD), Some(HostAction::QuickLoad));
    assert_eq!(host_action(CODE_QUICK_SAVE), Some(HostAction::QuickSave));
    assert_eq!(HostAction::QuickLoad.button(), b"ES.GAMEMAIN.BTN.QLOAD");
}

#[test]
fn legacy_pad_slots_keep_their_codes() {
    assert_eq!(pad_button_code(0), 1);
    assert_eq!(pad_button_code(1), 2);
    assert_eq!(pad_button_code(4), 6);
    assert_eq!(pad_button_code(6), 18);
    assert_eq!(pad_button_code(9), 15);
    assert_eq!(pad_button_code(10), 19);
    for slot in [5, 8, 17, 255] {
        assert_eq!(pad_button_code(slot), 0, "slot {slot} is unbound");
    }
}

#[test]
fn pulse_codes_map_to_native_hotkeys() {
    assert_eq!(pulse_button_name(CODE_AUTO), Some("KEY_A"));
    assert_eq!(pulse_button_name(CODE_BACKLOG), Some("KEY_BS"));
    assert_eq!(pulse_button_name(CODE_ENTER), Some("KEY_ENTER"));
    assert_eq!(pulse_button_name(24), None);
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
fn pulse_actions_fire_only_on_press_when_no_modal_screen() {
    for code in [CODE_AUTO, CODE_BACKLOG, CODE_ENTER] {
        let down = button_actions(code, true, UiFlags::default(), false, false, false);
        assert!(matches!(down.actions[0], Some(ButtonAction::PulseInput(_))));
        let up = button_actions(code, false, UiFlags::default(), false, false, false);
        assert_eq!(up.actions, [None, None, None]);
    }
}

#[test]
fn screen_state_machine_gates_open_shortcuts_and_second_press_confirm() {
    let plain = UiFlags::default();
    let qload = button_actions(CODE_QUICK_LOAD, true, plain, false, false, false);
    assert_eq!(
        qload.actions[0],
        Some(ButtonAction::TriggerButton(b"ES.GAMEMAIN.BTN.QLOAD"))
    );

    let in_qload = UiFlags {
        screen: Some(ScreenKind::QuickLoad),
        ..UiFlags::default()
    };
    let confirm_qload = button_actions(CODE_QUICK_LOAD, true, in_qload, false, false, false);
    assert_eq!(
        confirm_qload.actions[0],
        Some(ButtonAction::TriggerButton(b"ES.QLOADCONF.BTN.YES"))
    );

    let in_qsave = UiFlags {
        screen: Some(ScreenKind::QuickSave),
        ..UiFlags::default()
    };
    let confirm_qsave = button_actions(CODE_QUICK_SAVE, true, in_qsave, false, false, false);
    assert_eq!(
        confirm_qsave.actions[0],
        Some(ButtonAction::TriggerButton(b"ES.QSAVE.BTN.YES"))
    );
    assert_eq!(
        button_actions(CODE_QUICK_SAVE, false, in_qsave, false, false, false).actions,
        [None, None, None]
    );

    let in_prevsel = UiFlags {
        screen: Some(ScreenKind::PrevSelect),
        ..UiFlags::default()
    };
    assert_eq!(
        button_actions(CODE_PREV_SELECT, true, in_prevsel, false, false, false).actions[0],
        Some(ButtonAction::TriggerButton(b"ES.PREVSELCONF.BTN.YES"))
    );
}

#[test]
fn shortcut_gate_debounces_only_tracked_codes() {
    let mut gate = ShortcutGate::default();
    let t0 = Instant::now();
    assert!(gate.allow(18, t0));
    assert!(!gate.allow(18, t0 + Duration::from_millis(100)));
    assert!(gate.allow(16, t0 + Duration::from_millis(20)));
    assert!(gate.allow(18, t0 + Duration::from_millis(250)));
    gate.reset();
    assert!(gate.allow(18, t0 + Duration::from_millis(251)));
}

#[test]
fn b_routes_close_for_each_open_screen_and_blocks_conflicting_shortcuts() {
    let cases = [
        (ScreenKind::Menu, b"ES.MENU.BTN.BACK".as_slice()),
        (ScreenKind::Config, b"ES.CONFIG.BTN.BACK".as_slice()),
        (ScreenKind::FontSelect, b"ES.CONFIGSELFONT.FONT.CLOSE".as_slice()),
        (ScreenKind::Save, b"ES.SAVE.BTN.BACK".as_slice()),
        (ScreenKind::Load, b"ES.LOAD.BTN.BACK".as_slice()),
        (ScreenKind::QuickSave, b"ES.QSAVE.BTN.NO".as_slice()),
        (ScreenKind::PrevSelect, b"ES.PREVSELCONF.BTN.NO".as_slice()),
    ];
    for (screen, expected_close) in cases {
        let ui = UiFlags {
            screen: Some(screen),
            config_visible: screen == ScreenKind::Config,
            ..UiFlags::default()
        };
        for code in [16u8, 17, 18, 19, 20, 21, 22, 23, 24, 25] {
            let allow_self_confirm = matches!(
                (screen, code),
                (ScreenKind::QuickSave, CODE_QUICK_SAVE)
                    | (ScreenKind::QuickLoad, CODE_QUICK_LOAD)
                    | (ScreenKind::PrevSelect, CODE_PREV_SELECT)
            );
            let out = button_actions(code, true, ui, false, false, false);
            if allow_self_confirm {
                assert!(matches!(out.actions[0], Some(ButtonAction::TriggerButton(_))));
            } else {
                assert_eq!(
                    out.actions,
                    [None, None, None],
                    "code {code} must not fire while {screen:?} is open"
                );
            }
        }
        assert_eq!(
            button_actions(2, true, ui, false, false, false).actions[0],
            Some(ButtonAction::TriggerButton(expected_close))
        );
        assert_eq!(
            button_actions(2, true, ui, true, false, false).actions,
            [None, None, None]
        );
    }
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
}

#[test]
fn pad_button_code_handles_full_u8_domain_without_panics() {
    for slot in 0..=255u8 {
        let code = pad_button_code(slot);
        if matches!(slot, 5 | 8 | 17..=255) {
            assert_eq!(code, 0);
        }
    }
    assert_eq!(pad_button_code(3), 17);
    assert_eq!(pad_button_code(8), 0, "R3 is unbound");
    assert_eq!(pad_button_code(12), 8);
    assert_eq!(pad_button_code(13), 9);
    assert_eq!(pad_button_code(14), 10);
}

#[test]
fn title_state_routes_plus_to_title_config_and_ignores_gameplay_shortcuts() {
    let title_ui = UiFlags {
        base_screen: Some(ScreenKind::Title),
        ..UiFlags::default()
    };
    for code in [16u8, 17, 19, 20] {
        assert_eq!(
            button_actions(code, true, title_ui, false, false, true).actions,
            [None, None, None]
        );
    }
    assert_eq!(
        button_actions(18, true, title_ui, false, false, false).actions[0],
        Some(ButtonAction::TriggerButton(b"ES.TITLE.BTN.CONFIG"))
    );
    assert_eq!(
        button_actions(18, true, UiFlags::default(), false, false, false).actions[0],
        Some(ButtonAction::TriggerButton(b"ES.GAMEMAIN.BTN.MENU"))
    );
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
