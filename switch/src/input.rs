use std::time::Duration;
use std::time::Instant;

use yu_vm::screen_state::ScreenKind;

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
    pub fn button(self) -> &'static [u8] {
        match self {
            Self::SaveMenu => b"ES.GAMEMAIN.BTN.SAVE",
            Self::LoadMenu => b"ES.GAMEMAIN.BTN.LOAD",
            Self::Config => b"ES.GAMEMAIN.BTN.MENU",
            Self::QuickSave => b"ES.GAMEMAIN.BTN.QSAVE",
            Self::QuickLoad => b"ES.GAMEMAIN.BTN.QLOAD",
            Self::CloseConfig => b"ES.CONFIG.BTN.BACK",
        }
    }

    pub(crate) fn title_button(self) -> &'static [u8] {
        match self {
            Self::Config => b"ES.TITLE.BTN.CONFIG",
            _ => self.button(),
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
    pub base_screen: Option<yu_vm::screen_state::ScreenKind>,
    pub config_visible: bool,
    pub quick_load_dialog: bool,
    pub quick_save_dialog: bool,
    pub prev_select_dialog: bool,
    pub help_visible: bool,
    pub screen: Option<yu_vm::screen_state::ScreenKind>,
}

pub const SHORTCUT_DEBOUNCE: Duration = Duration::from_millis(250);

#[derive(Debug)]
pub struct ShortcutGate {
    last: [Option<Instant>; 256],
}

impl Default for ShortcutGate {
    fn default() -> Self {
        Self {
            last: std::array::from_fn(|_| None),
        }
    }
}

impl ShortcutGate {
    pub fn allow(&mut self, code: u8, now: Instant) -> bool {
        if !self.ready(code, now) {
            return false;
        }
        self.record(code, now);
        true
    }

    pub fn ready(&self, code: u8, now: Instant) -> bool {
        match self.last[usize::from(code)] {
            Some(prev) => now.saturating_duration_since(prev) >= SHORTCUT_DEBOUNCE,
            None => true,
        }
    }

    pub fn record(&mut self, code: u8, now: Instant) {
        self.last[usize::from(code)] = Some(now);
    }

    pub fn reset(&mut self) {
        self.last.fill(None);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonAction {
    SetInput(&'static str, bool),
    PulseInput(&'static str),
    TriggerButton(&'static [u8]),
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

pub fn button_actions(
    code: u8,
    pressed: bool,
    ui: UiFlags,
    cancel_pending: bool,
    b_backspace: bool,
    title: bool,
) -> ButtonOutcome {
    let active_screen = ui.screen.or(if ui.config_visible {
        Some(ScreenKind::Config)
    } else {
        None
    });
    let base_title = if ui.base_screen.is_some() {
        ui.base_screen == Some(ScreenKind::Title)
    } else {
        title
    };

    if code == 2 {
        if pressed {
            if cancel_pending && active_screen.is_some() {
                return ButtonOutcome::none(b_backspace);
            }
            match active_screen {
                Some(ScreenKind::FontSelect) => {
                    return ButtonOutcome::single(
                        ButtonAction::TriggerButton(b"ES.CONFIGSELFONT.FONT.CLOSE"),
                        b_backspace,
                    );
                }
                Some(ScreenKind::Config) => {
                    return ButtonOutcome::single(ButtonAction::TriggerButton(b"ES.CONFIG.BTN.BACK"), b_backspace);
                }
                Some(ScreenKind::Menu) => {
                    return ButtonOutcome::single(ButtonAction::TriggerButton(b"ES.MENU.BTN.BACK"), b_backspace);
                }
                Some(ScreenKind::Save) => {
                    return ButtonOutcome::single(ButtonAction::TriggerButton(b"ES.SAVE.BTN.BACK"), b_backspace);
                }
                Some(ScreenKind::Load) => {
                    return ButtonOutcome::single(ButtonAction::TriggerButton(b"ES.LOAD.BTN.BACK"), b_backspace);
                }
                Some(ScreenKind::QuickSave) => {
                    return ButtonOutcome::single(ButtonAction::TriggerButton(b"ES.QSAVE.BTN.NO"), b_backspace);
                }
                Some(ScreenKind::QuickLoad) => {
                    return ButtonOutcome::single(ButtonAction::SetInput("MOUSE_R", true), b_backspace);
                }
                Some(ScreenKind::PrevSelect) => {
                    return ButtonOutcome::single(ButtonAction::TriggerButton(b"ES.PREVSELCONF.BTN.NO"), b_backspace);
                }
                _ => {}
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
        if let Some(action) = host_action(code) {
            if base_title && action != HostAction::Config {
                return ButtonOutcome::none(b_backspace);
            }
            match action {
                HostAction::QuickSave if active_screen == Some(ScreenKind::QuickSave) => {
                    return ButtonOutcome::single(ButtonAction::TriggerButton(b"ES.QSAVE.BTN.YES"), b_backspace);
                }
                HostAction::QuickLoad if active_screen == Some(ScreenKind::QuickLoad) => {
                    return ButtonOutcome::single(ButtonAction::TriggerButton(b"ES.QLOADCONF.BTN.YES"), b_backspace);
                }
                _ => {}
            }
            if active_screen.is_some() {
                return ButtonOutcome::none(b_backspace);
            }
            let name = if action == HostAction::Config && base_title {
                action.title_button()
            } else {
                action.button()
            };
            return ButtonOutcome::single(ButtonAction::TriggerButton(name), b_backspace);
        }
        if code == CODE_PREV_SELECT {
            if active_screen == Some(ScreenKind::PrevSelect) {
                return ButtonOutcome::single(ButtonAction::TriggerButton(b"ES.PREVSELCONF.BTN.YES"), b_backspace);
            }
            if active_screen.is_some() {
                return ButtonOutcome::none(b_backspace);
            }
            return ButtonOutcome::single(ButtonAction::PulseInput("KEY_P"), b_backspace);
        }
        if active_screen.is_some() && pulse_button_name(code).is_some() {
            return ButtonOutcome::none(b_backspace);
        }
        if let Some(button) = pulse_button_name(code) {
            return ButtonOutcome::single(ButtonAction::PulseInput(button), b_backspace);
        }
        return multi_input(code, true, b_backspace);
    }

    if pulse_button_name(code).is_some() || code == CODE_PREV_SELECT || code == CODE_QUICK_LOAD {
        return ButtonOutcome::none(b_backspace);
    }
    multi_input(code, false, b_backspace)
}

fn multi_input(code: u8, pressed: bool, b_backspace: bool) -> ButtonOutcome {
    let names = button_names(code);
    let mut out = ButtonOutcome::none(b_backspace);
    for (slot, &name) in names.iter().take(out.actions.len()).enumerate() {
        out.actions[slot] = Some(ButtonAction::SetInput(name, pressed));
    }
    out
}
