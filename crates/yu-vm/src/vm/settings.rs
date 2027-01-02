pub struct Settings {
    pub(crate) background_exec: bool,

    pub(crate) screensaver_allowed: bool,

    pub(crate) window_exec_max: i64,

    pub(crate) window_exec_min: i64,

    pub(crate) window_exec_close: i64,

    pub(crate) window_exec_caption: i64,

    pub(crate) command_enable: Vec<u8>,
}

impl Settings {
    pub(crate) fn window_exec(&self, which: &str) -> i64 {
        match which {
            "MAX" => self.window_exec_max,
            "MIN" => self.window_exec_min,
            "CAPTION" => self.window_exec_caption,

            _ => self.window_exec_close,
        }
    }
    pub(crate) fn set_window_exec(&mut self, which: &str, v: i64) {
        let v = i64::from(v as i8);
        match which {
            "MAX" => self.window_exec_max = v,
            "MIN" => self.window_exec_min = v,
            "CAPTION" => self.window_exec_caption = v,
            _ => self.window_exec_close = v,
        }
    }
    pub fn background_exec_enabled(&self) -> bool {
        self.background_exec
    }
    pub fn screensaver_allowed(&self) -> bool {
        self.screensaver_allowed
    }
    pub fn command_enable(&self) -> &[u8] {
        &self.command_enable
    }
}
