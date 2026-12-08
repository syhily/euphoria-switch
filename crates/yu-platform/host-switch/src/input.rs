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

pub(crate) fn button_name(code: u8) -> Option<&'static str> {
    match code {
        1 | 13 => Some("MOUSE_L"),
        2 | 14 => Some("MOUSE_R"),
        3 => Some("KEY_SPACE"),
        4 => Some("KEY_TAB"),
        5 | 6 => Some("KEY_ESC"),
        7 => Some("KEY_UP"),
        8 => Some("KEY_DOWN"),
        9 => Some("KEY_LEFT"),
        10 => Some("KEY_RIGHT"),
        11 => Some("MOUSE_U"),
        12 => Some("MOUSE_D"),
        15 => Some("KEY_CTRL"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{apply_axis_event, button_name, host_action, HostAction, YuEvent};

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
        assert_eq!(button_name(1), Some("MOUSE_L"));
        assert_eq!(button_name(13), Some("MOUSE_L"));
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
