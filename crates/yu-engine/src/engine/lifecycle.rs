use std::sync::Arc;
use std::time::Instant;

use yu_model::input::InputTimeline;
use yu_vm::Vm;

use crate::CliResult;
use crate::engine::Engine;
use crate::engine::FrameReport;
use crate::engine::Lifecycle;
use crate::engine::RealtimeClock;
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

    #[must_use]
    pub fn lifecycle(&self) -> Lifecycle {
        if self.lifecycle.exited {
            Lifecycle::Exited {
                restart: self.lifecycle.restart_requested,
            }
        } else if self.lifecycle.main_finished && self.live_tasks() == 0 {
            Lifecycle::Finished
        } else {
            Lifecycle::Running
        }
    }

    #[must_use]
    pub fn is_suspended(&self) -> bool {
        self.lifecycle.suspended
    }

    pub fn set_host_suspended(&mut self, suspended: bool) {
        if self.lifecycle.suspended == suspended {
            return;
        }
        self.lifecycle.suspended = suspended;
        self.release_all_inputs();
        if suspended {
            self.input.pulses.clear();
            if let Some(audio) = self.audio.audio.as_mut() {
                audio.set_suspended(true);
            }
        } else {
            self.clock.reset(Instant::now());
            if let Some(audio) = self.audio.audio.as_mut() {
                audio.set_suspended(false);
            }
            if let Some(sound) = self.audio.sound.clone()
                && let Some(audio) = self.audio.audio.as_mut()
            {
                audio.attach(sound);
            }
        }
    }

    pub fn script_errors(&self) -> Vec<String> {
        self.vm
            .as_ref()
            .map_or_default(|vm| vm.reports.script_errors().to_vec())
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

    pub fn set_menu_code(&mut self, code: i64) {
        if let Some(vm) = self.vm.as_mut() {
            vm.screens.set_menu_code(code);
        }
    }

    pub fn set_window_host_state(&self, no: u8, host: yu_gfx::WindowHostState) {
        if let Some(state) = &self.state {
            state.borrow_mut().windows_state.set_window_host_state(no, host);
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
            .map_or_default(|s| s.borrow_mut().chrome.take_menu_popup_requests())
    }

    pub fn background_exec_enabled(&self) -> bool {
        self.vm.as_ref().is_some_and(|vm| vm.settings.background_exec_enabled())
    }

    pub fn take_mouse_warp(&mut self) -> (Option<i64>, Option<i64>) {
        self.state
            .as_ref()
            .map_or((None, None), |s| s.borrow_mut().pointer_state.take_mouse_warp())
    }

    pub fn mouse_cursor_command(&self) -> (i64, Vec<u8>, (u32, u32)) {
        self.state.as_ref().map_or((0, Vec::new(), (0, 0)), |s| {
            let b = s.borrow();
            let (kind, asset, hx, hy) = {
                let (k, a, (hx, hy)) = b.pointer_state.mouse_cursor_info();
                (k, a.to_vec(), hx, hy)
            };
            (kind, asset, (hx, hy))
        })
    }

    pub fn custom_cursor_snapshot(&self) -> Option<(u32, u32, Vec<u8>, u32, u32)> {
        let state = self.state.as_ref()?;
        let mut b = state.borrow_mut();
        b.pointer_state.clear_custom_cursor_dirty();
        b.pointer_state.custom_cursor_snapshot()
    }

    pub fn text_tunnel(&self) -> Option<yu_format::text::TunnelTable> {
        self.vm.as_ref().and_then(|vm| vm.script_text.text_tunnel()).cloned()
    }

    pub fn main_window_state(&self) -> Option<yu_gfx::WindowState> {
        self.state
            .as_ref()
            .and_then(|s| s.borrow().windows_state.windows.get(&0).cloned())
    }

    pub fn tray_state(&self) -> Option<yu_gfx::TrayState> {
        self.state.as_ref().map(|s| s.borrow().chrome.tray_state().clone())
    }

    pub fn menu_items_for(&self, root_id: &[u8]) -> Vec<yu_gfx::MenuItemInfo> {
        self.state
            .as_ref()
            .map_or_default(|s| s.borrow().menu_items_for(root_id))
    }

    pub fn pending_dialogs(&self) -> &[yu_vm::dialog::DialogRequest] {
        match self.vm.as_ref() {
            Some(vm) => vm.dialogs.pending_dialogs(),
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

    pub fn restart(&mut self) -> CliResult<()> {
        self.vm = None;
        self.state = None;
        self.input.timeline = InputTimeline::new();
        self.input.held.clear();
        self.input.pressed_for.clear();
        self.input.deferred_release.clear();
        self.input.pulses.clear();
        self.input.released_for_next.clear();
        self.input.repressed_for_next.clear();
        self.input.cursor = (0, 0);
        self.frame = 0;
        self.lifecycle.main_finished = false;
        self.lifecycle.restart_requested = false;
        self.lifecycle.exited = false;
        self.lifecycle.suspended = false;
        self.render.last_frame = None;
        self.render.last_surface = None;
        self.report.last_report = FrameReport::empty(0);
        self.report.last_catch_up = Default::default();
        self.render.last_render = None;
        self.render.last_frame_build_ms = 0.0;
        self.prefetch.prefetch_scripts.clear();
        self.prefetch.prefetch_scripts_scratch.clear();
        self.audio.sound_diags.clear();
        self.report.frame_diag_totals.clear();
        if let Some(audio) = &mut self.audio.audio {
            audio.detach();
        }

        let restart_opts = self.opts.clone();
        let BootBundle {
            mut vm,
            state,
            sound,
            save_host,
            viewport,
            capture_bridge,
            auxiliary_store,
            tunnel,
            ..
        } = boot(&self.project, &restart_opts)?;
        crate::engine::font::apply_default_font_script_aliases(&mut vm, &restart_opts);
        self.text.text_composer.borrow_mut().set_tunnel(tunnel.clone());
        self.render.renderer.set_text_tunnel(tunnel);
        self.vm = Some(vm);
        connect_command_text(&mut state.borrow_mut(), self.text.text_composer.clone());
        self.render
            .renderer
            .textures_mut()
            .set_resident_assets(state.borrow().assets.resident_assets());
        self.render.renderer.reset();
        if self.render.renderer.install_surface_sink(&state) {
            log::info!(target: "yu-render", "[surface-sink] gpu command sink reinstalled after restart");
        }
        self.state = Some(state);
        self.audio.sound = sound;
        self.movie_audio.movie_audio_file = None;
        self.movie_audio.movie_audio_buf.clear();
        self.movie_audio.movie_audio_samples = 0;
        self.movie_audio.movie_audio_track = false;
        self.movie_audio.movie_audio_born = false;
        self.movie_audio.movie_audio_silent_ticks = 0;
        self.movie_audio.movie_audio_stats_base = yu_sound::movie::MovieAudioStats::default();
        self.movie_audio.movie_audio_silent_warned = false;
        self.save_host = save_host;
        self.capture_bridge = capture_bridge;
        self.auxiliary_store = auxiliary_store;
        if let (Some(audio), Some(sound)) = (&mut self.audio.audio, &self.audio.sound) {
            audio.attach(Arc::clone(sound));
        }
        self.render.viewport = viewport;

        self.clock = RealtimeClock::new(Instant::now());
        Ok(())
    }
}
