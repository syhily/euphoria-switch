pub fn button_name_for_vk(vk: u16) -> Option<String> {
    let base: &str = match vk {
        0x41..=0x5A => {
            const LETTERS: [&str; 26] = [
                "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S", "T", "U",
                "V", "W", "X", "Y", "Z",
            ];
            LETTERS[usize::from(vk - 0x41)]
        }
        0x30..=0x39 => {
            const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
            DIGITS[usize::from(vk - 0x30)]
        }
        0x60..=0x69 => {
            const NUMS: [&str; 10] = ["NUM0", "NUM1", "NUM2", "NUM3", "NUM4", "NUM5", "NUM6", "NUM7", "NUM8", "NUM9"];
            NUMS[usize::from(vk - 0x60)]
        }
        0x70..=0x87 => {
            const FKEYS: [&str; 24] = [
                "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "F13", "F14", "F15", "F16", "F17",
                "F18", "F19", "F20", "F21", "F22", "F23", "F24",
            ];
            FKEYS[usize::from(vk - 0x70)]
        }
        0x08 => "BS",
        0x09 => "TAB",
        0x0D => "ENTER",
        0x10 | 0xA0 | 0xA1 => "SHIFT",
        0x11 | 0xA2 | 0xA3 => "CTRL",
        0x12 | 0xA4 | 0xA5 => "ALT",
        0x1B => "ESC",
        0x20 => "SPACE",
        0x21 => "PAGEUP",
        0x22 => "PAGEDOWN",
        0x23 => "END",
        0x24 => "HOME",
        0x25 => "LEFT",
        0x26 => "UP",
        0x27 => "RIGHT",
        0x28 => "DOWN",
        0x2D => "INSERT",
        0x2E => "DELETE",
        0x2F => "HELP",
        0x6A => "NUMMUL",
        0x6B => "NUMADD",
        0x6D => "NUMSUB",
        0x6E => "NUMDEC",
        0x6F => "NUMDIV",
        0x90 => "NUMLOCK",
        0x91 => "SCROLL",
        0xBA => "SEMICOLON",
        0xBB => "COLON",
        0xBC => "COMMA",
        0xBD => "HYPHEN",
        0xBE => "PERIOD",
        0xBF => "SLASH",
        0xC0 => "AT",
        0xDB => "LEFTBRACKET",
        0xDC => "YEN",
        0xDD => "RIGHTBRACKET",
        0xDE => "CIRCUMFLEX",
        0xE2 => "BACKSLASH",
        _ => return None,
    };
    Some(format!("KEY_{base}"))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub fn fit_viewport(out_w: f64, out_h: f64, game_w: f64, game_h: f64) -> ViewportRect {
    let out_w = out_w.max(1.0);
    let out_h = out_h.max(1.0);
    let game_w = game_w.max(1.0);
    let game_h = game_h.max(1.0);
    let scale = (out_w / game_w).min(out_h / game_h);
    let width = game_w * scale;
    let height = game_h * scale;
    ViewportRect {
        x: (out_w - width) * 0.5,
        y: (out_h - height) * 0.5,
        width,
        height,
    }
}

pub fn client_point_to_game(
    x: f64,
    y_from_top: f64,
    view_w: f64,
    view_h: f64,
    game_w: u32,
    game_h: u32,
) -> Option<(i64, i64)> {
    if view_w <= 0.0 || view_h <= 0.0 || game_w == 0 || game_h == 0 {
        return None;
    }
    let rect = fit_viewport(view_w, view_h, f64::from(game_w), f64::from(game_h));
    let nx = (x - rect.x) / rect.width;
    let ny = (y_from_top - rect.y) / rect.height;
    if !(0.0..=1.0).contains(&nx) || !(0.0..=1.0).contains(&ny) {
        return None;
    }
    let gx = (nx * f64::from(game_w.saturating_sub(1))).round() as i64;
    let gy = (ny * f64::from(game_h.saturating_sub(1))).round() as i64;
    Some((gx, gy))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vk_mapping_matches_original_windows_keys() {
        assert_eq!(button_name_for_vk(0x0D).as_deref(), Some("KEY_ENTER"));
        assert_eq!(button_name_for_vk(0x1B).as_deref(), Some("KEY_ESC"));
        assert_eq!(button_name_for_vk(0x08).as_deref(), Some("KEY_BS"));
        assert_eq!(button_name_for_vk(0x2E).as_deref(), Some("KEY_DELETE"));
        assert_eq!(button_name_for_vk(u16::from(b'H')).as_deref(), Some("KEY_H"));
        assert_eq!(button_name_for_vk(0x7B).as_deref(), Some("KEY_F12"));
        assert_eq!(button_name_for_vk(0x69).as_deref(), Some("KEY_NUM9"));
        assert_eq!(button_name_for_vk(0x2D).as_deref(), Some("KEY_INSERT"));
        for vk in [
            0x08u16, 0x09, 0x0D, 0x10, 0x11, 0x12, 0x1B, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x2D, 0x2E,
            0x6A, 0x6B, 0x6D, 0x6E, 0x6F, 0x90, 0x91,
        ] {
            let name = button_name_for_vk(vk).unwrap();
            let base = name.strip_prefix("KEY_").unwrap();
            assert!(
                yu_model::input::button_code(base).is_some(),
                "VK {vk:#x} mapped to {name} which is not in engine button ABI"
            );
        }
        for letter in b'A'..=b'Z' {
            let name = button_name_for_vk(u16::from(letter)).unwrap();
            assert!(yu_model::input::button_code(name.strip_prefix("KEY_").unwrap()).is_some());
        }
        for n in 0..10u16 {
            let main_k = button_name_for_vk(0x30 + n).unwrap();
            let pad_k = button_name_for_vk(0x60 + n).unwrap();
            assert!(yu_model::input::button_code(main_k.trim_start_matches("KEY_")).is_some());
            assert!(yu_model::input::button_code(pad_k.trim_start_matches("KEY_")).is_some());
        }
    }

    #[test]
    fn window_point_maps_into_aspect_fitted_game_viewport() {
        let (cx, cy) = client_point_to_game(640.0, 360.0, 1280.0, 720.0, 1024, 768).unwrap();
        assert!((cx - 512).abs() <= 1);
        assert!((cy - 384).abs() <= 1);
        assert!(client_point_to_game(10.0, 10.0, 1280.0, 720.0, 1024, 768).is_none());
    }
}
