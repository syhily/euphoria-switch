#[derive(Clone, Copy)]
pub struct YuEvent {
    pub kind: u8,
    pub code: u8,
    pub value: u8,
    pub x: f32,
    pub y: f32,
}

impl YuEvent {
    pub fn quit() -> Self {
        Self {
            kind: 0,
            code: 0,
            value: 0,
            x: 0.0,
            y: 0.0,
        }
    }

    pub fn button(code: u8, pressed: bool) -> Self {
        Self {
            kind: 1,
            code,
            value: u8::from(pressed),
            x: 0.0,
            y: 0.0,
        }
    }

    pub fn cursor(x: f32, y: f32) -> Self {
        Self {
            kind: 2,
            code: 0,
            value: 0,
            x,
            y,
        }
    }

    pub fn pad_button(button: u8, pressed: bool) -> Self {
        Self {
            kind: 3,
            code: button,
            value: u8::from(pressed),
            x: 0.0,
            y: 0.0,
        }
    }

    pub fn axis(kind: u8, x: f32) -> Self {
        Self {
            kind,
            code: 0,
            value: 0,
            x,
            y: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostAction {
    SaveMenu,
    LoadMenu,
    Config,
    QuickSave,
    QuickLoad,
    CloseConfig,
}

impl HostAction {
    pub fn label(self) -> &'static [u8] {
        match self {
            Self::SaveMenu => b"ES.GAMEMAIN.BTN.SAVE.ON",
            Self::LoadMenu => b"ES.GAMEMAIN.BTN.LOAD.ON",
            Self::Config => b"ES.GAMEMAIN.BTN.MENU.ON",
            Self::QuickSave => b"ES.GAMEMAIN.BTN.QSAVE.ON",
            Self::QuickLoad => b"ES.GAMEMAIN.BTN.QLOAD.ON",
            Self::CloseConfig => b"ES.CONFIG.BTN.BACK.ON",
        }
    }

    pub fn title_label(self) -> &'static [u8] {
        match self {
            Self::Config => b"ES.TITLE.BTN.CONFIG.ON",
            _ => self.label(),
        }
    }
}

pub const CODE_QUICK_SAVE: u8 = 19;
pub const CODE_QUICK_LOAD: u8 = 20;
pub const CODE_AUTO: u8 = 21;
pub const CODE_BACKLOG: u8 = 22;
pub const CODE_PREV_SELECT: u8 = 23;
pub const CODE_SKIP: u8 = 24;
pub const CODE_ENTER: u8 = 25;

pub fn pad_button_code(button: u8) -> u8 {
    match button {
        0 => 1,
        1 => 2,
        2 => 16,
        3 => 17,
        4 => 6,
        6 => 18,
        7 => CODE_BACKLOG,
        8 => CODE_AUTO,
        9 => 15,
        10 => CODE_QUICK_SAVE,
        11 => 7,
        12 => 8,
        13 => 9,
        14 => 10,
        15 => CODE_QUICK_LOAD,
        16 => CODE_SKIP,
        _ => 0,
    }
}

pub fn host_action(code: u8) -> Option<HostAction> {
    match code {
        16 => Some(HostAction::SaveMenu),
        17 => Some(HostAction::LoadMenu),
        18 => Some(HostAction::Config),
        CODE_QUICK_SAVE => Some(HostAction::QuickSave),
        CODE_QUICK_LOAD => Some(HostAction::QuickLoad),
        _ => None,
    }
}

pub fn button_names(code: u8) -> &'static [&'static str] {
    match code {
        1 | 13 => &["MOUSE_L"],
        2 => &["MOUSE_R"],
        14 => &["MOUSE_R", "KEY_ESC"],
        3 => &["KEY_SPACE"],
        4 => &["KEY_TAB"],
        5 | 6 => &["KEY_ESC"],
        7 => &["KEY_UP"],
        8 => &["KEY_DOWN"],
        9 => &["KEY_LEFT"],
        10 => &["KEY_RIGHT"],
        11 => &["MOUSE_U"],
        12 => &["MOUSE_D"],
        15 => &["KEY_CTRL"],
        _ => &[],
    }
}

pub fn pulse_button_name(code: u8) -> Option<&'static str> {
    match code {
        CODE_AUTO => Some("KEY_A"),
        CODE_BACKLOG => Some("KEY_BS"),
        CODE_SKIP => Some("KEY_N"),
        CODE_ENTER => Some("KEY_ENTER"),
        _ => None,
    }
}

pub fn right_stick_x_direction(scroll_y: f32, stick_x: f32) -> i8 {
    const DEADZONE: f32 = 0.6;
    const AXIS_RATIO: f32 = 1.5;
    if stick_x.abs() < DEADZONE || stick_x.abs() <= scroll_y.abs() * AXIS_RATIO {
        0
    } else if stick_x < 0.0 {
        -1
    } else {
        1
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UiFlags {
    pub config_visible: bool,
    pub quick_load_dialog: bool,
    pub quick_save_dialog: bool,
    pub prev_select_dialog: bool,
    pub help_visible: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonAction {
    SetInput(&'static str, bool),
    PulseInput(&'static str),
    ActivateLabel(&'static [u8]),
    ActivateTaskLabel { task: &'static str, label: &'static [u8] },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonOutcome {
    pub actions: [Option<ButtonAction>; 3],
    pub b_backspace: bool,
}

impl ButtonOutcome {
    pub const fn none(b_backspace: bool) -> Self {
        Self {
            actions: [None, None, None],
            b_backspace,
        }
    }

    fn single(action: ButtonAction, b_backspace: bool) -> Self {
        Self {
            actions: [Some(action), None, None],
            b_backspace,
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = ButtonAction> + '_ {
        self.actions.iter().flatten().copied()
    }
}

pub fn quick_load_confirm_label() -> &'static [u8] {
    b"ES.QLOADCONF.BTN.YES.ON"
}

pub fn quick_save_confirm_label() -> &'static [u8] {
    b"ES.QSAVE.BTN.YES.ON"
}

pub fn prev_select_confirm_label() -> &'static [u8] {
    b"ES.PREVSELCONF.BTN.YES.ON"
}

pub fn button_actions(
    code: u8,
    pressed: bool,
    ui: UiFlags,
    cancel_pending: bool,
    b_backspace: bool,
    title: bool,
) -> ButtonOutcome {
    if code == 2 {
        if pressed {
            if ui.config_visible {
                if cancel_pending {
                    return ButtonOutcome::none(b_backspace);
                }
                return ButtonOutcome::single(
                    ButtonAction::ActivateTaskLabel {
                        task: config_task(title),
                        label: HostAction::CloseConfig.label(),
                    },
                    b_backspace,
                );
            }
            let as_backspace = ui.help_visible;
            let key = if as_backspace { "KEY_BS" } else { "MOUSE_R" };
            return ButtonOutcome::single(ButtonAction::SetInput(key, true), as_backspace);
        }
        let key = if b_backspace { "KEY_BS" } else { "MOUSE_R" };
        return ButtonOutcome {
            actions: [Some(ButtonAction::SetInput(key, false)), None, None],
            b_backspace: false,
        };
    }

    if pressed {
        if ui.config_visible
            && (code == 18 || code == CODE_QUICK_LOAD || code == CODE_PREV_SELECT || pulse_button_name(code).is_some())
        {
            return ButtonOutcome::none(b_backspace);
        }
        if let Some(button) = pulse_button_name(code) {
            return ButtonOutcome::single(ButtonAction::PulseInput(button), b_backspace);
        }
        if code == CODE_PREV_SELECT {
            let action = if ui.prev_select_dialog {
                ButtonAction::ActivateLabel(prev_select_confirm_label())
            } else {
                ButtonAction::PulseInput("KEY_P")
            };
            return ButtonOutcome::single(action, b_backspace);
        }
        if let Some(action) = host_action(code) {
            let resolved = match action {
                HostAction::QuickLoad if ui.quick_load_dialog => {
                    return ButtonOutcome::single(ButtonAction::ActivateLabel(quick_load_confirm_label()), b_backspace);
                }
                HostAction::QuickSave if ui.quick_save_dialog => {
                    return ButtonOutcome::single(ButtonAction::ActivateLabel(quick_save_confirm_label()), b_backspace);
                }
                _ => action,
            };
            let label = if resolved == HostAction::Config && title {
                resolved.title_label()
            } else {
                resolved.label()
            };
            return ButtonOutcome::single(
                ButtonAction::ActivateTaskLabel {
                    task: config_task(title),
                    label,
                },
                b_backspace,
            );
        }
        if code == CODE_QUICK_LOAD || code == CODE_PREV_SELECT {
            return ButtonOutcome::none(b_backspace);
        }
        return multi_input(code, true, b_backspace);
    }

    if pulse_button_name(code).is_some() || code == CODE_PREV_SELECT || code == CODE_QUICK_LOAD {
        return ButtonOutcome::none(b_backspace);
    }
    multi_input(code, false, b_backspace)
}

const fn config_task(title: bool) -> &'static str {
    if title { "es.IDSubTask" } else { "es.IDBtnTask" }
}

fn multi_input(code: u8, pressed: bool, b_backspace: bool) -> ButtonOutcome {
    let names = button_names(code);
    let mut out = ButtonOutcome::none(b_backspace);
    for (slot, &name) in names.iter().take(out.actions.len()).enumerate() {
        out.actions[slot] = Some(ButtonAction::SetInput(name, pressed));
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::ButtonAction;
    use super::CODE_AUTO;
    use super::CODE_BACKLOG;
    use super::CODE_ENTER;
    use super::CODE_PREV_SELECT;
    use super::CODE_QUICK_LOAD;
    use super::CODE_QUICK_SAVE;
    use super::CODE_SKIP;
    use super::HostAction;
    use super::UiFlags;
    use super::button_actions;
    use super::button_names;
    use super::host_action;
    use super::pad_button_code;
    use super::pulse_button_name;
    use super::right_stick_x_direction;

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
}
