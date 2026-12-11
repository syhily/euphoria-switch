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

pub(crate) fn apply_axis_event(pointer_stick: &mut (f32, f32), scroll_y: &mut f32, event: &YuEvent) {
    match event.kind {
        5 => pointer_stick.0 = event.x,
        6 => pointer_stick.1 = event.x,
        7 => *scroll_y = event.x,
        _ => {}
    }
}

pub(crate) const POINTER_MAX_SPEED: f32 = 900.0;

pub(crate) fn pointer_velocity(stick: (f32, f32), elapsed: f32) -> (f32, f32) {
    let length = stick.0.hypot(stick.1);
    if length <= 0.0 {
        return (0.0, 0.0);
    }
    let curve = length.min(1.0);
    let speed = POINTER_MAX_SPEED * curve * curve * curve;
    let scale = speed * elapsed / length;
    (stick.0 * scale, stick.1 * scale)
}

pub(crate) fn advance_pointer_axis(current: i64, carry: f32, delta: f32, limit: i64) -> (i64, f32) {
    let value = current as f32 + carry + delta;
    let integer = value.trunc() as i64;
    let fraction = value - integer as f32;
    if integer < 0 {
        (0, 0.0)
    } else if integer > limit {
        (limit, 0.0)
    } else {
        (integer, fraction)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HostAction {
    SaveMenu,
    LoadMenu,
    Config,
    QuickSave,
    CloseConfig,
}

impl HostAction {
    pub(crate) fn label(self) -> &'static [u8] {
        match self {
            Self::SaveMenu => b"ES.GAMEMAIN.BTN.SAVE.ON",
            Self::LoadMenu => b"ES.GAMEMAIN.BTN.LOAD.ON",
            Self::Config => b"ES.GAMEMAIN.BTN.MENU.ON",
            Self::QuickSave => b"ES.GAMEMAIN.BTN.QSAVE.ON.LEnd",
            Self::CloseConfig => b"ES.CONFIG.BTN.BACK.ON",
        }
    }

    pub(crate) fn title_label(self) -> &'static [u8] {
        match self {
            Self::Config => b"ES.TITLE.BTN.CONFIG.ON",
            _ => self.label(),
        }
    }
}

pub(crate) fn pad_button_code(button: u8) -> u8 {
    match button {
        0 => 1,
        1 => 2,
        2 => 16,
        3 => 17,
        4 => 6,
        6 => 18,
        9 => 15,
        10 => 19,
        11 => 7,
        12 => 8,
        13 => 9,
        14 => 10,
        _ => 0,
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

#[cfg(test)]
mod tests {
    use super::{
        advance_pointer_axis, apply_axis_event, button_names, host_action, pad_button_code, pointer_velocity,
        HostAction, YuEvent,
    };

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
    fn pointer_speed_starts_slow_and_accelerates() {
        let (slow, _) = pointer_velocity((0.25, 0.0), 1.0);
        let (mid, _) = pointer_velocity((0.5, 0.0), 1.0);
        let (fast, _) = pointer_velocity((1.0, 0.0), 1.0);

        assert!((slow - 14.0625).abs() < 0.001);
        assert!((mid - 112.5).abs() < 0.001);
        assert!((fast - 900.0).abs() < 0.001);
        assert!(slow < mid / 4.0);
        assert!(mid < fast / 4.0);
    }

    #[test]
    fn pointer_diagonal_stays_within_max_speed() {
        let (dx, dy) = pointer_velocity((1.0, 1.0), 1.0);
        assert!((dx.hypot(dy) - 900.0).abs() < 0.001);
    }

    #[test]
    fn subpixel_pointer_movement_is_accumulated() {
        let (x, carry) = advance_pointer_axis(10, 0.0, 0.4, 100);
        assert_eq!(x, 10);
        assert!((carry - 0.4).abs() < 0.001);

        let (x, carry) = advance_pointer_axis(x, carry, 0.4, 100);
        assert_eq!(x, 10);
        assert!((carry - 0.8).abs() < 0.001);

        let (x, carry) = advance_pointer_axis(x, carry, 0.4, 100);
        assert_eq!(x, 11);
        assert!((carry - 0.2).abs() < 0.001);
    }

    #[test]
    fn pointer_axis_clamps_without_keeping_fraction() {
        assert_eq!(advance_pointer_axis(100, 0.5, 10.0, 100), (100, 0.0));
        assert_eq!(advance_pointer_axis(0, 0.5, -10.0, 100), (0, 0.0));
    }

    #[test]
    fn a_and_touch_map_to_left_click() {
        assert_eq!(button_names(1), &["MOUSE_L"]);
        assert_eq!(button_names(13), &["MOUSE_L"]);
    }

    #[test]
    fn b_cancels_once_without_also_sending_escape() {
        assert_eq!(button_names(2), &["MOUSE_R"]);
        assert_eq!(button_names(1), &["MOUSE_L"]);
    }

    #[test]
    fn special_buttons_have_distinct_game_actions() {
        assert_eq!(host_action(16), Some(HostAction::SaveMenu));
        assert_eq!(host_action(17), Some(HostAction::LoadMenu));
        assert_eq!(host_action(18), Some(HostAction::Config));
        assert_eq!(host_action(19), Some(HostAction::QuickSave));
        assert_eq!(HostAction::SaveMenu.label(), b"ES.GAMEMAIN.BTN.SAVE.ON");
        assert_eq!(HostAction::LoadMenu.label(), b"ES.GAMEMAIN.BTN.LOAD.ON");
        assert_eq!(HostAction::Config.label(), b"ES.GAMEMAIN.BTN.MENU.ON");
        assert_eq!(HostAction::QuickSave.label(), b"ES.GAMEMAIN.BTN.QSAVE.ON.LEnd");
    }

    #[test]
    fn config_entry_and_cancel_use_page_specific_scripts() {
        assert_eq!(HostAction::Config.title_label(), b"ES.TITLE.BTN.CONFIG.ON");
        assert_eq!(HostAction::CloseConfig.label(), b"ES.CONFIG.BTN.BACK.ON");
    }

    #[test]
    fn joydual_right_face_buttons_keep_their_game_actions() {
        assert_eq!(pad_button_code(0), 1);
        assert_eq!(pad_button_code(1), 2);
        assert_eq!(pad_button_code(2), 16);
        assert_eq!(pad_button_code(3), 17);
        assert_eq!(pad_button_code(6), 18);
        assert_eq!(pad_button_code(10), 19);
    }

    #[test]
    fn joydual_left_direction_buttons_map_to_engine_direction_keys() {
        assert_eq!(pad_button_code(11), 7);
        assert_eq!(pad_button_code(12), 8);
        assert_eq!(pad_button_code(13), 9);
        assert_eq!(pad_button_code(14), 10);
        assert_eq!(button_names(pad_button_code(11)), &["KEY_UP"]);
        assert_eq!(button_names(pad_button_code(12)), &["KEY_DOWN"]);
        assert_eq!(button_names(pad_button_code(13)), &["KEY_LEFT"]);
        assert_eq!(button_names(pad_button_code(14)), &["KEY_RIGHT"]);
    }
}
