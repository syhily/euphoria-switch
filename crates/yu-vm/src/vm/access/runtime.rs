use std::collections::BTreeMap;

use crate::vm::AotStats;
use crate::vm::NativeProfile;
use crate::vm::Vm;

impl Vm {
    pub(crate) fn menu_code(&self) -> i64 {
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

    pub fn request_window_maximize(&mut self) {
        self.set_window_exec("MAX", 1);
    }

    pub fn request_window_minimize(&mut self) {
        self.set_window_exec("MIN", 1);
    }

    pub fn request_window_caption(&mut self) {
        self.set_window_exec("CAPTION", 1);
    }

    pub fn pending_dialogs(&self) -> &[crate::dialog::DialogRequest] {
        &self.dialogs
    }

    pub fn dialog_of_task(&self, task: &str) -> Option<u64> {
        self.dialogs.iter().find(|d| d.task == task).map(|d| d.id)
    }

    pub fn clipboard(&self) -> &[u8] {
        &self.clipboard
    }

    pub fn set_clipboard(&mut self, bytes: Vec<u8>) {
        self.clipboard = bytes;
    }

    pub fn command_enable(&self) -> &[u8] {
        &self.command_enable
    }

    pub fn unimplemented_cmds(&self) -> &BTreeMap<String, u64> {
        &self.unimplemented_cmds
    }

    pub fn executed_commands(&self) -> u64 {
        self.executed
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

    pub fn script_slot_hits(&self) -> u64 {
        self.script_slot_hits
    }

    pub fn script_error_reported(&self) -> bool {
        self.script_error_reported
    }

    pub(crate) fn note_script_slot(&mut self) {
        self.script_slot_hits = self.script_slot_hits.saturating_add(1);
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
