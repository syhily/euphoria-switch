pub fn parse_pad_name(name: &str) -> Option<(&str, bool)> {
    let button = name.trim_start_matches('_');
    let is_num = name.starts_with("_PADNUM_");
    button
        .strip_prefix("PADNUM_")
        .or_else(|| button.strip_prefix("PAD_"))
        .map(|rest| (rest, is_num))
}

pub fn pad_code(rest: &str, indices: &[i64]) -> Option<i64> {
    match (rest, indices) {
        ("UP" | "DOWN" | "LEFT" | "RIGHT", [n]) => {
            let dir = match rest {
                "UP" => 0,
                "DOWN" => 1,
                "LEFT" => 2,
                _ => 3,
            };
            Some(yu_model::input::pad_dir_code(dir, *n))
        }
        ("BUTTON", [n, m]) => Some(yu_model::input::pad_button_code(*n, *m)),
        (button, [n]) if button.starts_with("BUTTON") => {
            let number = button["BUTTON".len()..].parse::<i64>().ok()?;
            (1..=32)
                .contains(&number)
                .then(|| yu_model::input::pad_button_code(*n, number - 1))
        }
        _ => None,
    }
}
