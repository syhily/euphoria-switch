use std::sync::Arc;
use std::time::Instant;

use yu_model::input::InputTimeline;
use yu_vm::Vm;

use crate::CliResult;
use crate::engine::Engine;
use crate::engine::FrameReport;
use crate::engine::Lifecycle;
use crate::engine::RealtimeClock;
use crate::engine::Renderer;
use crate::engine::boot::BootBundle;
use crate::engine::boot::boot;
use crate::engine::connect_command_text;

impl Engine {
    #[must_use]
    pub fn live_tasks(&self) -> usize {
        self.vm.as_ref().map_or(0, Vm::live_tasks)
    }

    pub fn read_variable(
        &self,
        var: yu_model::value::VarRef,
        indices: &[i64],
    ) -> Option<Result<yu_model::value::Value, yu_diag::Diag>> {
        self.vm.as_ref().map(|vm| vm.store().read(var, indices))
    }

    pub fn write_variable(
        &mut self,
        var: yu_model::value::VarRef,
        indices: &[i64],
        value: &yu_model::value::Value,
    ) -> Option<Result<(), yu_diag::Diag>> {
        self.vm.as_mut().map(|vm| vm.write_variable(var, indices, value))
    }

    pub fn vm_task_debug_json(&self) -> Option<String> {
        let vm = self.vm.as_ref()?;
        let mut out = String::from("[");
        for (i, n) in vm.scheduler().nodes().iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"name\":{:?},\"script\":{},\"pc\":{},\"wait_frames\":{},\"deadline_ms\":{},\"priority\":{},\"enabled\":{},\"active\":{},\"finished\":{}}}",
                n.id, n.script_id, n.pc, n.wait_frames, n.deadline_ms.unwrap_or(0), n.priority, n.enabled, n.active, n.finished
            ));
        }
        out.push(']');
        Some(out)
    }

    pub fn vm_store_text(&self) -> String {
        self.vm.as_ref().map_or_else(String::new, |vm| vm.store().store_text())
    }

    #[must_use]
    pub fn lifecycle(&self) -> Lifecycle {
        if self.exited {
            Lifecycle::Exited {
                restart: self.restart_requested,
            }
        } else if self.main_finished && self.live_tasks() == 0 {
            Lifecycle::Finished
        } else {
            Lifecycle::Running
        }
    }

    pub fn resume(&mut self) {
        self.set_host_suspended(false);
    }

    #[must_use]
    pub fn is_suspended(&self) -> bool {
        self.suspended
    }

    pub fn set_host_suspended(&mut self, suspended: bool) {
        if self.suspended == suspended {
            return;
        }
        self.suspended = suspended;
        self.release_all_inputs();
        if suspended {
            self.pulses.clear();
            if let Some(audio) = self.audio.as_mut() {
                audio.set_suspended(true);
            }
        } else {
            self.clock.reset(Instant::now());
            if let Some(audio) = self.audio.as_mut() {
                audio.set_suspended(false);
            }
            if let Some(sound) = self.sound.clone()
                && let Some(audio) = self.audio.as_mut()
            {
                audio.attach(sound);
            }
        }
    }

    pub fn script_errors(&self) -> Vec<String> {
        self.vm.as_ref().map_or_default(|vm| vm.script_errors().to_vec())
    }

    pub fn take_diags(&mut self) -> Vec<yu_diag::Diag> {
        self.vm.as_mut().map_or_default(|vm| vm.take_diags())
    }

    pub fn set_registry_host(&mut self, host: Box<dyn yu_model::event::RegistryHost>) {
        if let Some(vm) = self.vm.as_mut() {
            vm.set_registry_host(host);
        }
    }

    pub fn request_window_close(&mut self) {
        if let Some(vm) = self.vm.as_mut() {
            vm.request_window_close();
        }
    }

    pub fn request_window_minimize(&mut self) {
        if let Some(vm) = self.vm.as_mut() {
            vm.request_window_minimize();
        }
    }

    pub fn menu_code(&self) -> i64 {
        self.vm.as_ref().map_or(0, |vm| vm.menu_code_value())
    }

    pub fn set_window_exec_var(&mut self, which: &str, value: i64) {
        if let Some(vm) = self.vm.as_mut() {
            vm.set_window_exec_pub(which, value);
        }
    }

    pub fn set_menu_code(&mut self, code: i64) {
        if let Some(vm) = self.vm.as_mut() {
            vm.set_menu_code(code);
        }
    }

    pub fn set_window_host_state(&self, no: u8, host: yu_gfx::WindowHostState) {
        if let Some(state) = &self.state {
            state.borrow_mut().set_window_host_state(no, host);
        }
    }

    pub fn take_window_host_requests(&mut self) -> Vec<yu_gfx::WindowState> {
        self.state
            .as_ref()
            .map_or_default(|s| s.borrow_mut().take_window_host_requests(255))
    }

    pub fn take_menu_popup_requests(&mut self) -> Vec<(Option<Vec<u8>>, i64)> {
        self.state
            .as_ref()
            .map_or_default(|s| s.borrow_mut().take_menu_popup_requests())
    }

    pub fn background_exec_enabled(&self) -> bool {
        self.vm.as_ref().is_some_and(|vm| vm.background_exec_enabled())
    }

    pub fn take_mouse_warp(&mut self) -> (Option<i64>, Option<i64>) {
        self.state
            .as_ref()
            .map_or((None, None), |s| s.borrow_mut().take_mouse_warp())
    }

    pub fn mouse_cursor_command(&self) -> (i64, Vec<u8>, (u32, u32)) {
        self.state.as_ref().map_or((0, Vec::new(), (0, 0)), |s| {
            let b = s.borrow();
            let (kind, asset, hx, hy) = {
                let (k, a, (hx, hy)) = b.mouse_cursor_info();
                (k, a.to_vec(), hx, hy)
            };
            (kind, asset, (hx, hy))
        })
    }

    pub fn custom_cursor_snapshot(&self) -> Option<(u32, u32, Vec<u8>, u32, u32)> {
        let state = self.state.as_ref()?;
        let mut b = state.borrow_mut();
        b.clear_custom_cursor_dirty();
        b.custom_cursor_snapshot()
    }

    pub fn text_tunnel(&self) -> Option<yu_format::text::TunnelTable> {
        self.vm.as_ref().and_then(|vm| vm.text_tunnel()).cloned()
    }

    pub fn clipboard_bytes(&self) -> &[u8] {
        self.vm.as_ref().map_or(&[][..], |vm| vm.clipboard())
    }

    pub fn set_clipboard_bytes(&mut self, bytes: Vec<u8>) {
        if let Some(vm) = self.vm.as_mut() {
            vm.set_clipboard_bytes(bytes);
        }
    }

    pub fn main_window_state(&self) -> Option<yu_gfx::WindowState> {
        self.state.as_ref().and_then(|s| s.borrow().windows.get(&0).cloned())
    }

    pub fn script_windows_rev(&self) -> u64 {
        self.state.as_ref().map_or(0, |s| s.borrow().script_windows_rev())
    }

    pub fn set_window_minimize_flag(&self, no: u8, minimized: bool) {
        if let Some(state) = &self.state {
            state.borrow_mut().request_window_minimize_flag(no, minimized);
        }
    }

    pub fn tray_state(&self) -> Option<yu_gfx::TrayState> {
        self.state.as_ref().map(|s| s.borrow().tray_state().clone())
    }

    pub fn menu_items_for(&self, root_id: &[u8]) -> Vec<yu_gfx::MenuItemInfo> {
        self.state
            .as_ref()
            .map_or_default(|s| s.borrow().menu_items_for(root_id))
    }

    pub fn pending_dialogs(&self) -> &[yu_vm::dialog::DialogRequest] {
        match self.vm.as_ref() {
            Some(vm) => vm.pending_dialogs(),
            None => &[],
        }
    }

    pub fn answer_dialog(&mut self, id: u64, button: u8, text: Option<&[u8]>) -> Result<(), yu_diag::Diag> {
        match self.vm.as_mut() {
            Some(vm) => vm.answer_dialog(id, button, text),
            None => Err(yu_model::diag::recoverable(
                yu_model::code::rt::CMD_SLOT,
                yu_diag::Boundary::Script,
                format!("DIALOG#{id} cannot be answered: engine not started (no VM)"),
            )),
        }
    }

    #[doc(hidden)]
    pub fn debug_text_state(&self) -> Option<(Vec<u8>, Vec<u8>)> {
        self.vm.as_ref().map(|vm| (vm.text_bytes().to_vec(), vm.text_flags()))
    }

    pub fn restart(&mut self) -> CliResult<()> {
        self.vm = None;
        self.state = None;
        self.timeline = InputTimeline::new();
        self.held.clear();
        self.pressed_for.clear();
        self.deferred_release.clear();
        self.pulses.clear();
        self.released_for_next.clear();
        self.repressed_for_next.clear();
        self.cursor = (0, 0);
        self.frame = 0;
        self.main_finished = false;
        self.restart_requested = false;
        self.exited = false;
        self.suspended = false;
        self.last_frame = None;
        self.last_surface = None;
        self.last_report = FrameReport::empty(0);
        self.last_render = None;
        self.last_frame_build_ms = 0.0;
        self.last_preload_ms = 0.0;
        self.last_preload_assets = 0;
        self.last_preload_errors = 0;
        self.prefetch_scripts.clear();
        self.prefetch_scripts_scratch.clear();
        self.tick_history.clear();
        self.render_history.clear();
        self.events_drained = 0;
        self.sound_diags.clear();
        self.frame_diag_totals.clear();
        if let Some(audio) = &mut self.audio {
            audio.detach();
        }

        let mut restart_opts = self.opts.clone();
        restart_opts.with_icon = false;
        let BootBundle {
            mut vm,
            state,
            sound,
            save_host,
            viewport,
            capture_bridge,
            display,
            ..
        } = boot(&self.project, &restart_opts)?;
        crate::engine::font::apply_default_font_script_aliases(&mut vm, &restart_opts);
        {
            let mut ct = self.command_text.borrow_mut();
            ct.set_tunnel(display.tunnel);
        }
        self.vm = Some(vm);
        if self.graphics_profile.take().is_some() {
            self.enable_graphics_profile();
        }
        connect_command_text(&mut state.borrow_mut(), self.command_text.clone());
        self.renderer
            .textures_mut()
            .set_resident_assets(state.borrow().resident_assets());
        self.state = Some(state);
        self.sound = sound;
        self.movie_audio_file = None;
        self.movie_audio_buf.clear();
        self.movie_audio_samples = 0;
        self.movie_audio_track = false;
        self.movie_audio_born = false;
        self.movie_audio_silent_ticks = 0;
        self.movie_audio_stats_base = yu_sound::movie::MovieAudioStats::default();
        self.movie_audio_silent_warned = false;
        self.save_host = save_host;
        self.capture_bridge = capture_bridge;
        if let Some(bridge) = self.capture_bridge.as_mut() {
            match &self.renderer {
                Renderer::Wgpu(renderer) => {
                    bridge.set_source(renderer.snapshot_source());
                    bridge.set_eager(false);
                }
                Renderer::Soft(_) => bridge.set_eager(true),
            }
        }
        if let (Some(audio), Some(sound)) = (&mut self.audio, &self.sound) {
            audio.attach(Arc::clone(sound));
        }
        self.viewport = viewport;
        self.renderer.reset();

        self.clock = RealtimeClock::new(Instant::now());
        self.last_clock_drop_ms = 0;
        Ok(())
    }
}
