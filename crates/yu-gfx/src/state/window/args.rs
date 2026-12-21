use yu_model::value::Value;

use crate::state::GfxState;
use crate::state::node::OwnedArg;
use crate::state::query::int_arg;

pub(super) struct WindowArgs {
    pub no: Option<i64>,
    pub cgid: Option<Vec<u8>>,
    pub caption: Option<Vec<u8>>,
    pub e: Option<i64>,
    pub a: Option<i64>,
    pub x: Option<i64>,
    pub y: Option<i64>,
    pub sx: Option<i64>,
    pub sy: Option<i64>,
    pub z: Option<i64>,
    pub fullscreen: Option<i64>,
    pub fullscreen_button: Option<i64>,
    pub max_mode: Option<i64>,
    pub min_mode: Option<i64>,
    pub wsx: Option<i64>,
    pub wsy: Option<i64>,
    pub minimized: Option<i64>,
    pub maximized: Option<i64>,
    pub close_mode: Option<i64>,
    pub flash: Option<i64>,
    pub flash_time: Option<i64>,
    pub active: Option<i64>,
    pub menu_id: Option<Vec<u8>>,
    pub resize_flag: Option<i64>,
    pub unknown: Vec<String>,
}

impl GfxState {
    pub(super) fn parse_window_args(&mut self, resolved: &[OwnedArg]) -> WindowArgs {
        let mut args = WindowArgs {
            no: None,
            cgid: None,
            caption: None,
            e: None,
            a: None,
            x: None,
            y: None,
            sx: None,
            sy: None,
            z: None,
            fullscreen: None,
            fullscreen_button: None,
            max_mode: None,
            min_mode: None,
            wsx: None,
            wsy: None,
            minimized: None,
            maximized: None,
            close_mode: None,
            flash: None,
            flash_time: None,
            active: None,
            menu_id: None,
            resize_flag: None,
            unknown: Vec::new(),
        };
        for r in resolved {
            let Some(name) = r.name.as_deref() else {
                self.arg_slot_missing("WINDOW", r.slot);
                continue;
            };
            match name {
                "NO" => match int_arg(&r.value) {
                    Some(n) => args.no = Some(n),
                    None => self.arg_type("WINDOW", name, "integer", &r.value),
                },
                "CGID" => match &r.value {
                    Value::Str(b) => args.cgid = Some(b.clone()),
                    _ => self.arg_type("WINDOW", name, "string", &r.value),
                },
                "E" => match int_arg(&r.value) {
                    Some(n) => args.e = Some(n),
                    None => self.arg_type("WINDOW", name, "integer", &r.value),
                },
                "A" => match int_arg(&r.value) {
                    Some(n) => args.a = Some(n),
                    None => self.arg_type("WINDOW", name, "integer", &r.value),
                },
                "X" => args.x = int_arg(&r.value),
                "Y" => args.y = int_arg(&r.value),
                "SX" => args.sx = int_arg(&r.value),
                "SY" => args.sy = int_arg(&r.value),
                "Z" => args.z = int_arg(&r.value),

                "CAPTION" => match &r.value {
                    Value::Str(b) => {
                        args.caption = Some(if b.is_empty() { b" ".to_vec() } else { b.clone() });
                    }
                    _ => self.arg_type("WINDOW", name, "string", &r.value),
                },
                "FULLSCREEN" => args.fullscreen = int_arg(&r.value),
                "FULLSCREENBUTTON" => args.fullscreen_button = int_arg(&r.value),

                "MINIMIZE" => args.minimized = int_arg(&r.value),

                "CLOSEMODE" => args.close_mode = int_arg(&r.value),

                "ACTIVE" => args.active = int_arg(&r.value),
                "MAXIMIZE" => args.maximized = int_arg(&r.value),

                "MAXMODE" => args.max_mode = int_arg(&r.value),
                "MINMODE" => args.min_mode = int_arg(&r.value),

                "WSX" => args.wsx = int_arg(&r.value),
                "WSY" => args.wsy = int_arg(&r.value),
                "FLASH" => args.flash = int_arg(&r.value),
                "FLASHTIME" => args.flash_time = int_arg(&r.value),
                "MENUID" => {
                    if let Value::Str(b) = &r.value {
                        args.menu_id = Some(b.clone());
                    }
                }
                "RESIZE" => args.resize_flag = int_arg(&r.value),
                "REGIONID" | "DRAGID" => {}
                other => args.unknown.push(other.to_string()),
            }
        }
        args
    }
}
