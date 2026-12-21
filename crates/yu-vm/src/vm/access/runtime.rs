use std::collections::BTreeMap;

use crate::vm::AotStats;
use crate::vm::NativeProfile;
use crate::vm::Vm;

impl Vm {
    pub(crate) fn menu_code(&self) -> i64 {
        self.menu_code
    }

    pub fn menu_code_value(&self) -> i64 {
        self.menu_code
    }

    pub fn set_menu_code(&mut self, code: i64) {
        self.menu_code = code;
    }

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

    pub fn request_window_close(&mut self) {
        self.set_window_exec("CLOSE", 1);
    }

    pub fn set_window_exec_pub(&mut self, which: &str, value: i64) {
        self.set_window_exec(which, value);
    }

    pub fn request_window_minimize(&mut self) {
        self.set_window_exec("MIN", 1);
    }

    pub fn pending_dialogs(&self) -> &[crate::dialog::DialogRequest] {
        &self.dialogs
    }

    pub fn clipboard(&self) -> &[u8] {
        &self.clipboard
    }

    pub fn set_clipboard_bytes(&mut self, bytes: Vec<u8>) {
        self.clipboard = bytes;
    }

    pub fn text_tunnel(&self) -> Option<&yu_format::text::TunnelTable> {
        self.display.tunnel.as_ref()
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

    pub fn unimplemented_cmds(&self) -> &BTreeMap<String, u64> {
        &self.unimplemented_cmds
    }

    pub fn aot_stats(&self) -> AotStats {
        self.aot_stats
    }

    pub fn set_native_profile(&mut self, enabled: bool) {
        self.native_profile = enabled.then(Box::default);
    }

    pub fn take_native_profile(&mut self) -> Option<NativeProfile> {
        self.native_profile.as_deref_mut().map(std::mem::take)
    }

    pub fn command_hits(&self) -> &[u64] {
        &self.command_hits.by_opcode
    }

    pub fn set_unfused(&mut self, enabled: bool) {
        self.unfused = enabled;
    }

    pub fn script_error_reported(&self) -> bool {
        self.script_error_reported
    }

    pub(crate) fn mark_script_error_reported(&mut self) {
        self.script_error_reported = true;
    }

    pub fn set_fps(&mut self, fps: u32, skip: bool) {
        self.fps = fps;
        self.skip = skip;
    }

    pub(crate) fn frame(&self) -> u64 {
        self.frame
    }
}
