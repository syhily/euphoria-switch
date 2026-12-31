mod render_stage;

use std::sync::Arc;
use std::time::Instant;

use yu_vm::task::ProgramExit;

use crate::CliResult;
use crate::Failure;
use crate::engine::Engine;
use crate::engine::FrameReport;
use crate::engine::RenderSink;
use crate::engine::RenderedFrame;
use crate::engine::SOUND_DIAG_CAP;
use crate::engine::expire_input_pulses;
use crate::engine::write_input_timeline;

pub(crate) struct PumpOutcome {
    commands_pumped: u64,
    pump_ms: f64,
    main_finished: bool,
    program_exit: Option<ProgramExit>,
}

impl Engine {
    pub fn tick(&mut self) -> CliResult<RenderedFrame> {
        let now_ms = (self.frame as u32).saturating_mul(16);
        if let Some(vm) = self.vm.as_mut() {
            vm.set_live_clock(None);
        }
        self.tick_inner(now_ms, 0, RenderSink::Offscreen)
    }

    pub(crate) fn tick_logic_step(&mut self, now_ms: u32) -> CliResult<PumpOutcome> {
        if self.vm.is_none() {
            return Err(Failure::runtime("engine not started"));
        }
        let tick_started = Instant::now();
        self.prefetch_active_scripts(true);
        self.sync_vm_text_window();

        let pump = self.pump_vm(now_ms, tick_started)?;
        self.prefetch_active_scripts(false);
        self.main_finished |= pump.main_finished;
        if let Some(exit) = &pump.program_exit {
            self.main_finished = true;
            self.restart_requested = exit.restart;
            self.exited = true;
        }

        self.frame = self.frame.saturating_add(1);
        self.sync_tick_input();
        Ok(pump)
    }

    pub(crate) fn tick_inner(
        &mut self,
        now_ms: u32,
        _audio_delta_ms: u32,
        sink: RenderSink,
    ) -> CliResult<RenderedFrame> {
        let tick_started = Instant::now();
        let pump = self.tick_logic_step(now_ms)?;
        self.drain_sound_diags();

        let skip_frame = self.vm.as_mut().expect("vm checked above").take_skip();
        let text_frame = self.collect_text_frame();
        self.run_tick_preloads();

        self.sync_movie_overlay(u64::from(now_ms));
        self.sync_movie_audio();
        self.sync_subtitles(u64::from(now_ms));

        let (frame, tick_ms, surface, report, rendered_now, render_ms, drawable) =
            self.apply_text_and_render_frame(text_frame, skip_frame, sink == RenderSink::Skip, tick_started)?;
        self.observe_capture(&frame, &surface);

        let out = FrameReport {
            frame: frame.frame,
            ops: report.ops_total as u32,
            skipped: report.skipped_ops_total,
            executed: report.ops_drawn as u32,
            passes: report.passes as u32,
            layers: report.layers as u32,
            active_layers: report.active_layers as u32,
            visible: report.visible_layers as u32,
            tick_ms,
            pump_ms: pump.pump_ms,

            render_ms,
            rendered: rendered_now,
            ms: tick_ms + render_ms,
            drawable,
            clock_ms: now_ms,
            commands: u32::try_from(pump.commands_pumped).unwrap_or(u32::MAX),
            catch_up: self.catch_up_frame_delta(),
        };
        self.accumulate_frame_diags(&frame);
        self.viewport = frame.viewport;
        if rendered_now {
            self.last_frame = Some(frame);
        }
        self.last_surface = Some(Arc::clone(&surface));
        self.last_report = out.clone();
        self.last_render = Some(Arc::clone(&report));
        Ok(RenderedFrame { surface, report: out })
    }

    fn catch_up_frame_delta(&mut self) -> yu_gfx::state::CatchUpStats {
        let current = match self.state.as_ref() {
            Some(state) => state.borrow().catch_up_stats(),
            None => Default::default(),
        };
        let delta = current.since(&self.last_catch_up);
        self.last_catch_up = current;
        delta
    }

    fn prefetch_active_scripts(&mut self, periodic: bool) {
        if !self.renderer.prefetch_enabled() || !periodic {
            return;
        }
        let mut declarations = None;
        if let Some(vm) = self.vm.as_mut() {
            vm.active_script_ids(&mut self.prefetch_scripts_scratch);
            if self.prefetch_scripts_scratch != self.prefetch_scripts
                || self.last_prefetch_scan_frame == 0
                || self.frame.saturating_sub(self.last_prefetch_scan_frame) >= 4
            {
                std::mem::swap(&mut self.prefetch_scripts, &mut self.prefetch_scripts_scratch);
                self.last_prefetch_scan_frame = self.frame;
                declarations = Some(vm.prefetch_scan(self.opts.tuning.prefetch_window));
            }
        }
        if let Some(scan) = declarations {
            if !scan.keys.is_empty() {
                self.renderer.prefetch_assets(&scan.keys);
                self.renderer.extend_warm_uploads(&scan.keys);
            }
            if !scan.texts.is_empty()
                && let Some(style) = self.state.as_ref().map(|state| state.borrow().style.clone())
            {
                self.renderer.prefetch_text(&scan.texts, &style);
            }
        }
    }

    fn sync_vm_text_window(&mut self) {
        let Some(vm) = self.vm.as_mut() else {
            return;
        };
        let layer = vm.text_layer_id();
        let size = self.state.as_ref().and_then(|state| {
            if layer.is_empty() {
                None
            } else {
                state.borrow().text_layer_surface(layer)
            }
        });
        vm.set_text_window(size);
    }

    fn pump_vm(&mut self, now_ms: u32, tick_started: Instant) -> CliResult<PumpOutcome> {
        let mut composer = self.renderer.text_composer();
        std::mem::swap(&mut *composer, &mut self.command_text.borrow_mut());
        let chain = self
            .vm
            .as_mut()
            .ok_or_else(|| Failure::runtime("engine not started"))?
            .tick_at(now_ms, &self.timeline);
        let t_vm = tick_started.elapsed();
        std::mem::swap(&mut *composer, &mut self.command_text.borrow_mut());
        let pump_ms = t_vm.as_secs_f64() * 1000.0;
        Ok(PumpOutcome {
            commands_pumped: chain.commands_pumped,
            pump_ms,
            main_finished: chain.main_finished,
            program_exit: chain.program_exit,
        })
    }

    fn drain_sound_diags(&mut self) {
        if let Some(sound) = &self.sound
            && let Some(mut guard) = yu_sound::SoundState::try_lock(sound)
        {
            let mut fresh = guard.take_diags();
            self.sound_diags.append(&mut fresh);
            if self.sound_diags.len() > SOUND_DIAG_CAP {
                let drop = self.sound_diags.len() / 2;
                self.sound_diags.drain(..drop);
            }
        }
    }

    fn collect_text_frame(&mut self) -> Option<yu_model::text::TextFrame> {
        let vm = self.vm.as_mut()?;
        if vm.text_output_mode() != 1 {
            return None;
        }
        let same =
            vm.text_layer_id() == self.text_layer_seq.as_slice() && vm.text_page_clear_seq() == self.text_page_seq;
        let since = if same { self.text_applied } else { 0 };
        let frame = vm.text_frame(since);
        self.text_applied = frame.total_steps;
        self.text_page_seq = frame.page_clear_seq;
        self.text_layer_seq.clone_from(&frame.layer_id);
        Some(frame)
    }

    fn sync_tick_input(&mut self) {
        let Some(vm) = self.vm.as_mut() else {
            return;
        };
        let warp = vm.take_cursor_warp();
        let (cursor_x, cursor_y) = vm.input().cursor();
        if let Some((x, y)) = warp {
            self.cursor = (x.unwrap_or(cursor_x), y.unwrap_or(cursor_y));
            self.sync_input();
        }
        self.released_for_next.clear();
        self.repressed_for_next.clear();
        expire_input_pulses(
            &mut self.pulses,
            &mut self.timeline,
            self.frame,
            &self.held,
            self.cursor,
        );
        if !self.deferred_release.is_empty() {
            let releases = std::mem::take(&mut self.deferred_release);
            for name in releases {
                self.held.remove(&name);
                self.pressed_for.remove(&name);
            }
        }
        write_input_timeline(
            &mut self.timeline,
            self.frame.saturating_add(1),
            &self.held,
            &std::collections::BTreeSet::new(),
            self.cursor,
        );
    }

    fn run_tick_preloads(&mut self) {
        let preloads = self
            .state
            .as_ref()
            .map_or_default(|state| state.borrow_mut().take_preloads());
        if preloads.is_empty() {
            return;
        }
        if self.renderer.prefetch_enabled() {
            self.renderer.prefetch_assets(&preloads);
        } else {
            self.renderer.preload_assets(&preloads);
        }
    }

    fn observe_capture(&mut self, frame: &yu_gfx::CompositorFrame, surface: &Arc<yu_render::core::Surface>) {
        self.renderer.refresh_snapshot_registry();
        if let Some(bridge) = &self.capture_bridge {
            bridge.set_last_screen(Some(Arc::clone(surface)));
        }
        if let Some(bridge) = &self.capture_bridge {
            let fresh = bridge.0.borrow_mut().observe(frame);
            if !fresh.is_empty() {
                if self.renderer.as_wgpu().is_some() {
                    for id in fresh {
                        if let Some(surface) = self.renderer.read_snapshot(id) {
                            bridge
                                .0
                                .borrow_mut()
                                .insert_mirror(id, surface.width, surface.height, surface.rgba);
                        }
                    }
                } else {
                    for id in fresh {
                        if let Some(surface) = self.renderer.read_snapshot(id) {
                            bridge
                                .0
                                .borrow_mut()
                                .insert_mirror_surface(id, std::sync::Arc::new(surface));
                        }
                    }
                }
            }
        }
    }
}
