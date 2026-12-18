use super::*;

pub fn sp_trace() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("YU_SP_TRACE").is_some())
}

pub fn has_image_extension(key: &[u8]) -> bool {
    has_image_extension_with(key, yu_format::Codec::Cp932)
}

pub(crate) fn has_image_extension_with(key: &[u8], codec: yu_format::Codec) -> bool {
    let mut start = 0;
    let mut i = 0;
    while i < key.len() {
        let step = codec.char_len_at(key, i);
        if step == 1 && (key[i] == b'/' || key[i] == b'\\') {
            start = i + 1;
        }
        i += step;
    }
    let name = &key[start..];
    match name.iter().rposition(|&b| b == b'.') {
        Some(0) | None => false,
        Some(_) => true,
    }
}

pub(crate) fn button_family_rest(name: &str) -> Option<&str> {
    let rest = name
        .strip_prefix("_KEY_")
        .or_else(|| name.strip_prefix("_MOUSE_"))?;
    let excluded = matches!(rest, "LAST" | "X" | "Y")
        || rest
            .strip_suffix(['0', '1', '2', '3'])
            .map(|base| matches!(base, "X" | "Y"))
            .unwrap_or(false)
        || rest
            .chars()
            .next()
            .map(|c| c.is_ascii_digit())
            .unwrap_or(true);
    (!excluded).then_some(rest)
}

pub fn domain_of(name: &str) -> Domain {
    if name.starts_with("CG") {
        Domain::Graphics
    } else if name.starts_with("SOUND")
        || name == "CDDA"
        || name == "MIDI"
        || name == "MIDIEND"
        || name == "MIDIINFO"
    {
        Domain::Sound
    } else if name == "SAVE" || name == "LOAD" || name.starts_with("SAVEINFO") || name == "SAVEEND"
    {
        Domain::Save
    } else if name.starts_with("FILE") {
        Domain::File
    } else if name.starts_with("MENU") {
        Domain::Menu
    } else if name.starts_with("WINDOW") {
        Domain::Window
    } else if name.starts_with("MOVIE") {
        Domain::Movie
    } else if name.starts_with("FLASH") {
        Domain::Flash
    } else if name.starts_with("EMOTE") {
        Domain::Emote
    } else if name.starts_with("SYSTEM") || name == "INPUT" || name == "MOUSE" {
        Domain::System
    } else if name.starts_with("FONT") {
        Domain::Graphics
    } else {
        Domain::Other
    }
}

pub fn math3d_project(
    lno: i64,
    lbg: i64,
    parent: i64,
    wsx: f64,
    wsy: f64,
    tip: i64,
    pos_scale: f64,
    f: &dyn Fn(i64) -> f64,
) -> (f64, f64, f64, f64) {
    let cam_x = f(3) * pos_scale + f(28);
    let cam_y = f(4) * pos_scale + f(29);
    let cam_z = f(5) + f(30);
    let def_z = f(27);
    let mx = f(20) / 100.0;
    let my = f(21) / 100.0;
    if tip != 0 {
        let x = f(13) * pos_scale - f(18) * f(16) / 100.0;
        let y = f(14) * pos_scale - f(19) * f(17) / 100.0;
        return (x, y, f(16), f(17));
    }

    let z_bg = ((cam_z + def_z - f(8)) / 100.0).exp2();
    let mut z_layer = ((cam_z + def_z - f(15)) / 100.0).exp2();
    let mut x = ((f(6) - f(9)) - cam_x * mx) * z_bg + f(11) * mx + wsx * 0.5;
    let mut y = f(12) * my + wsy * 0.5 + ((f(7) - f(10)) - cam_y * my) * z_bg;
    if lno != lbg {
        let bx = f(9) * z_bg + x;
        let by = y + f(10) * z_bg;
        if parent == 0 {
            x = bx + (f(13) * pos_scale * mx - f(18)) * z_layer;
            y = by + (f(14) * pos_scale * my - f(19)) * z_layer;
        } else {
            z_layer = ((cam_z + def_z - f(24)) / 100.0).exp2();
            x = bx + (((f(13) + f(22)) * pos_scale * mx - f(18)) - f(25)) * z_layer;
            y = by + (((f(14) + f(23)) * pos_scale * my - f(19)) - f(26)) * z_layer;
        }
    }
    x += f(18) * (100.0 - f(16)) * z_layer / 100.0;
    y += f(19) * (100.0 - f(17)) * z_layer / 100.0;
    (x, y, f(16) * z_layer, f(17) * z_layer)
}
