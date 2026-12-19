use std::sync::Arc;
use std::time::Instant;

use yu_model::input::InputTimeline;
use yu_vm::Vm;

use super::boot::BootBundle;
use crate::CliResult;
use crate::engine::Engine;
use crate::engine::FrameReport;
use crate::engine::Lifecycle;
use crate::engine::RealtimeClock;
use crate::engine::Renderer;
use crate::engine::boot::boot;
use crate::engine::connect_command_text;

impl Engine {
    pub fn main_finished(&self) -> bool {
        self.main_finished
    }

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
        self.vm.as_mut().map(|vm| vm.store_mut().write(var, indices, value))
    }

    pub fn vm_time(&self) -> Option<(u32, u32)> {
        self.vm.as_ref().map(|vm| (vm.tick_now_ms(), vm.start_ms()))
    }

    pub fn read_sysvar(&self, id: u16, indices: &[i64]) -> Option<Result<yu_model::value::Value, yu_diag::Diag>> {
        self.vm.as_ref().map(|vm| vm.debug_sysvar(id, indices))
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

    pub fn suspend(&mut self) {
        if self.suspended {
            return;
        }
        self.suspended = true;
        self.clock.reset(Instant::now());
        if let Some(audio) = self.audio.as_mut() {
            audio.detach();
        }
    }

    pub fn resume(&mut self) {
        if !self.suspended {
            return;
        }
        self.suspended = false;
        self.clock.reset(Instant::now());
        if let Some(sound) = self.sound.clone()
            && let Some(audio) = self.audio.as_mut()
        {
            audio.attach(sound);
        }
    }

    #[must_use]
    pub fn is_suspended(&self) -> bool {
        self.suspended
    }

    pub fn script_errors(&self) -> Vec<String> {
        self.vm
            .as_ref()
            .map(|vm| vm.script_errors().to_vec())
            .unwrap_or_default()
    }

    pub fn take_diags(&mut self) -> Vec<yu_diag::Diag> {
        self.vm.as_mut().map(|vm| vm.take_diags()).unwrap_or_default()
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

    #[doc(hidden)]
    pub fn debug_var_int(&self, id: u16) -> Option<i64> {
        self.vm.as_ref().and_then(|vm| {
            vm.store()
                .scalar_int(yu_model::value::VarRef::new(yu_model::value::VarSpace::At, id))
        })
    }

    #[doc(hidden)]
    pub fn debug_var_value(&self, id: u16) -> Option<yu_model::value::Value> {
        self.vm.as_ref().and_then(|vm| {
            let r = yu_model::value::VarRef::new(yu_model::value::VarSpace::Dollar, id);
            vm.store().slot(r).and_then(|s| s.first_value())
        })
    }

    pub fn drain_diags(&mut self) {
        self.drained_diags += self.take_diags().len() as u64;
        self.drained_diags += self.take_save_diags().len() as u64;
        self.drained_diags += self.sound_diags.len() as u64;
        self.sound_diags.clear();
    }

    pub fn diags_drained(&self) -> u64 {
        self.drained_diags
    }

    pub fn sound_diags_dropped(&self) -> u64 {
        self.sound_diags_dropped
    }

    pub fn restart(&mut self) -> CliResult<()> {
        self.vm = None;
        self.state = None;
        self.timeline = InputTimeline::new();
        self.held.clear();
        self.pressed_for.clear();
        self.deferred_release.clear();
        self.pulses.clear();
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
        self.last_capture_ms = 0.0;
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
        self.sound_diags_dropped = 0;
        self.drained_diags = 0;
        self.frame_diag_totals.clear();
        if let Some(audio) = &mut self.audio {
            audio.detach();
        }
        let started = Instant::now();

        let mut restart_opts = self.opts.clone();
        restart_opts.with_icon = false;
        let BootBundle {
            vm,
            state,
            sound,
            save_host,
            viewport,
            capture_bridge,
            ..
        } = boot(&self.project, &restart_opts)?;
        self.boot_ms = started.elapsed().as_secs_f64() * 1000.0;
        self.vm = Some(vm);
        if self.graphics_profile.take().is_some() {
            self.enable_graphics_profile();
        }
        connect_command_text(&mut state.borrow_mut(), self.command_text.clone());
        state
            .borrow_mut()
            .set_resident_assets(self.renderer.textures_mut().resident_assets());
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
                Renderer::Wgpu { renderer, .. } => {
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
