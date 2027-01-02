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
            vm.clock.set_live_clock(None);
        }
        self.tick_inner(now_ms, 0, RenderSink::Offscreen)
    }

    pub(crate) fn tick_logic_step(&mut self, now_ms: u32) -> CliResult<PumpOutcome> {
        if self.vm.is_none() {
            return Err(Failure::runtime("engine not started"));
        }
        let tick_started = Instant::now();
        self.auxiliary_store.borrow_mut().begin_frame();
        self.prefetch_active_scripts(true);
        self.sync_vm_text_window();

        let pump = self.pump_vm(now_ms, tick_started)?;
        self.prefetch_active_scripts(false);
        self.lifecycle.main_finished |= pump.main_finished;
        if let Some(exit) = &pump.program_exit {
            self.lifecycle.main_finished = true;
            self.lifecycle.restart_requested = exit.restart;
            self.lifecycle.exited = true;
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
        self.audio.drain_sound_diags();

        let skip_frame = self.vm.as_mut().expect("vm checked above").clock.take_skip();
        let text_frame = self.collect_text_frame();
        self.run_tick_preloads();

        self.sync_movie_overlay(u64::from(now_ms));
        self.sync_movie_audio();
        self.sync_subtitles(u64::from(now_ms));

        let (frame, tick_ms, surface, report, rendered_now, render_ms, drawable) =
            self.apply_text_and_render_frame(text_frame, skip_frame, sink == RenderSink::Skip, tick_started)?;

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
        self.render.viewport = frame.viewport;
        if rendered_now {
            self.render.last_frame = Some(frame);
        }
        self.render.last_surface = Some(Arc::clone(&surface));
        self.report.last_report = out.clone();
        self.render.last_render = Some(Arc::clone(&report));
        self.input.timeline.prune_before(self.frame);
        Ok(RenderedFrame { surface, report: out })
    }

    fn catch_up_frame_delta(&mut self) -> yu_gfx::state::CatchUpStats {
        let current = match self.state.as_ref() {
            Some(state) => state.borrow().catch_up.catch_up_stats(),
            None => Default::default(),
        };
        let delta = current.since(&self.report.last_catch_up);
        self.report.last_catch_up = current;
        delta
    }

    fn prefetch_active_scripts(&mut self, periodic: bool) {
        if !self.render.renderer.prefetch_enabled() || !periodic {
            return;
        }
        let mut declarations = None;
        if let Some(vm) = self.vm.as_mut() {
            vm.active_script_ids(&mut self.prefetch.prefetch_scripts_scratch);
            if self.prefetch.prefetch_scripts_scratch != self.prefetch.prefetch_scripts
                || self.prefetch.last_prefetch_scan_frame == 0
                || self.frame.saturating_sub(self.prefetch.last_prefetch_scan_frame) >= 4
            {
                std::mem::swap(
                    &mut self.prefetch.prefetch_scripts,
                    &mut self.prefetch.prefetch_scripts_scratch,
                );
                self.prefetch.last_prefetch_scan_frame = self.frame;
                declarations = Some(vm.prefetch_scan(self.opts.tuning.prefetch_window));
            }
        }
        if let Some(scan) = declarations {
            if !scan.keys.is_empty() {
                self.render.renderer.prefetch_assets(&scan.keys);
                self.render.renderer.extend_warm_uploads(&scan.keys);
            }
            if !scan.texts.is_empty()
                && let Some(style) = self.state.as_ref().map(|state| state.borrow().text.style.clone())
            {
                self.render.renderer.prefetch_text(&scan.texts, &style);
            }
        }
    }

    fn sync_vm_text_window(&mut self) {
        let Some(vm) = self.vm.as_mut() else {
            return;
        };
        let layer = vm.script_text.text_layer_id();
        let size = self.state.as_ref().and_then(|state| {
            if layer.is_empty() {
                None
            } else {
                state.borrow().text_layer_surface(layer)
            }
        });
        vm.script_text.set_text_window(size);
    }

    fn pump_vm(&mut self, now_ms: u32, tick_started: Instant) -> CliResult<PumpOutcome> {
        let chain = self
            .vm
            .as_mut()
            .ok_or_else(|| Failure::runtime("engine not started"))?
            .tick_at(now_ms, &self.input.timeline);
        let t_vm = tick_started.elapsed();
        let pump_ms = t_vm.as_secs_f64() * 1000.0;
        Ok(PumpOutcome {
            commands_pumped: chain.commands_pumped,
            pump_ms,
            main_finished: chain.main_finished,
            program_exit: chain.program_exit,
        })
    }

    fn collect_text_frame(&mut self) -> Option<yu_model::text::TextFrame> {
        let vm = self.vm.as_mut()?;
        if vm.script_text.text_output_mode() != 1 {
            return None;
        }
        let same = vm.script_text.text_layer_id() == self.text.text_layer_seq.as_slice()
            && vm.script_text.text_page_clear_seq() == self.text.text_page_seq;
        let since = if same { self.text.text_applied } else { 0 };
        let frame = vm.script_text.text_frame(since);
        self.text.text_applied = frame.total_steps;
        self.text.text_page_seq = frame.page_clear_seq;
        self.text.text_layer_seq.clone_from(&frame.layer_id);
        Some(frame)
    }

    fn sync_tick_input(&mut self) {
        let Some(vm) = self.vm.as_mut() else {
            return;
        };
        let warp = vm.inputs.take_cursor_warp();
        let (cursor_x, cursor_y) = vm.inputs.input().cursor();
        if let Some((x, y)) = warp {
            self.input.cursor = (x.unwrap_or(cursor_x), y.unwrap_or(cursor_y));
            self.sync_input();
        }
        self.input.released_for_next.clear();
        self.input.repressed_for_next.clear();
        expire_input_pulses(
            &mut self.input.pulses,
            &mut self.input.timeline,
            self.frame,
            &self.input.held,
            self.input.cursor,
        );
        if !self.input.deferred_release.is_empty() {
            let releases = std::mem::take(&mut self.input.deferred_release);
            for name in releases {
                self.input.held.remove(&name);
                self.input.pressed_for.remove(&name);
            }
        }
        write_input_timeline(
            &mut self.input.timeline,
            self.frame.saturating_add(1),
            &self.input.held,
            &std::collections::BTreeSet::new(),
            self.input.cursor,
        );
    }

    fn run_tick_preloads(&mut self) {
        let preloads = self
            .state
            .as_ref()
            .map_or_default(|state| state.borrow_mut().assets.take_preloads());
        if preloads.is_empty() {
            return;
        }
        if self.render.renderer.prefetch_enabled() {
            self.render.renderer.prefetch_assets(&preloads);
        } else {
            self.render.renderer.preload_assets(&preloads);
        }
    }
}
