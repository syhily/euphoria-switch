#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct YuEvent {
    pub(crate) kind: u8,
    pub(crate) code: u8,
    pub(crate) value: u8,
    pub(crate) _padding: u8,
    pub(crate) x: f32,
    pub(crate) y: f32,
}

pub(crate) fn apply_axis_event(
    pointer_stick: &mut (f32, f32),
    scroll_y: &mut f32,
    event: &YuEvent,
) {
    match event.kind {
        5 => pointer_stick.0 = event.x,
        6 => pointer_stick.1 = event.x,
        7 => *scroll_y = event.x,
        _ => {}
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HostAction {
    SaveMenu,
    LoadMenu,
    Config,
    QuickSave,
}

impl HostAction {
    pub(crate) fn button_id(self) -> &'static [u8] {
        match self {
            Self::SaveMenu => b"/BTN.SAVE",
            Self::LoadMenu => b"/BTN.LOAD",
            Self::Config => b"/BTN.CONFIG",
            Self::QuickSave => b"/BTN.QSAVE",
        }
    }
}

pub(crate) fn host_action(code: u8) -> Option<HostAction> {
    match code {
        16 => Some(HostAction::SaveMenu),
        17 => Some(HostAction::LoadMenu),
        18 => Some(HostAction::Config),
        19 => Some(HostAction::QuickSave),
        _ => None,
    }
}

pub(crate) fn button_names(code: u8) -> &'static [&'static str] {
    match code {
        1 | 13 => &["MOUSE_L"],
        2 | 14 => &["MOUSE_R", "KEY_ESC"],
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

#[cfg(test)]
mod tests {
    use super::{apply_axis_event, button_names, host_action, HostAction, YuEvent};

    #[test]
    fn left_stick_y_reads_transmitted_axis_value() {
        let event = YuEvent {
            kind: 6,
            code: 0,
            value: 0,
            _padding: 0,
            x: -0.75,
            y: 0.0,
        };
        let mut pointer_stick = (0.0, 0.0);
        let mut scroll_y = 0.0;

        apply_axis_event(&mut pointer_stick, &mut scroll_y, &event);

        assert_eq!(pointer_stick, (0.0, -0.75));
        assert_eq!(scroll_y, 0.0);
    }

    #[test]
    fn a_and_touch_map_to_left_click() {
        assert_eq!(button_names(1), &["MOUSE_L"]);
        assert_eq!(button_names(13), &["MOUSE_L"]);
    }

    #[test]
    fn b_cancels_and_returns_without_changing_confirm_behavior() {
        assert_eq!(button_names(2), &["MOUSE_R", "KEY_ESC"]);
        assert_eq!(button_names(1), &["MOUSE_L"]);
    }

    #[test]
    fn special_buttons_have_distinct_game_actions() {
        assert_eq!(host_action(16), Some(HostAction::SaveMenu));
        assert_eq!(host_action(17), Some(HostAction::LoadMenu));
        assert_eq!(host_action(18), Some(HostAction::Config));
        assert_eq!(host_action(19), Some(HostAction::QuickSave));
        assert_ne!(
            HostAction::SaveMenu.button_id(),
            HostAction::QuickSave.button_id()
        );
    }
}
