mod render_stage;

use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use yu_vm::task::ProgramExit;

use crate::CliResult;
use crate::Failure;
use crate::engine::Engine;
use crate::engine::FrameReport;
use crate::engine::RenderedFrame;
use crate::engine::Renderer;
use crate::engine::SOUND_DIAG_CAP;
use crate::engine::boot::push_history;
use crate::engine::expire_input_pulses;
use crate::engine::tick::render_stage::TickTimingMarks;
use crate::engine::write_input_timeline;

struct PumpOutcome {
    graphics_host: Option<Arc<crate::graphics_profile::GraphicsProfile>>,
    pump_profile: Option<Arc<crate::graphics_profile::PumpSample>>,
    commands_pumped: u64,
    t_vm: Duration,
    before_vm: Duration,
    pump_ms: f64,
    main_finished: bool,
    program_exit: Option<ProgramExit>,
}

impl Engine {
    pub fn tick(&mut self) -> CliResult<RenderedFrame> {
        let now_ms = (self.frame as u32).saturating_mul(self.opts.frame_ms());
        self.last_clock_drop_ms = 0;
        if let Some(vm) = self.vm.as_mut() {
            vm.set_live_clock(None);
        }
        self.tick_inner(now_ms, 0)
    }

    pub(crate) fn tick_inner(&mut self, now_ms: u32, _audio_delta_ms: u32) -> CliResult<RenderedFrame> {
        if self.vm.is_none() {
            return Err(Failure::runtime("engine not started"));
        }
        let tick_started = Instant::now();
        self.prefetch_active_scripts(true);
        self.sync_vm_text_window();

        let pump = self.pump_vm(now_ms, tick_started)?;
        self.prefetch_active_scripts(false);
        self.main_finished |= pump.main_finished;
        if let Some(exit) = pump.program_exit {
            self.main_finished = true;
            self.restart_requested = exit.restart;
            self.exited = true;
        }

        let sound_stats = self.drain_sound_stats();
        self.frame = self.frame.saturating_add(1);
        let events = self.vm.as_mut().expect("vm checked above").take_events();
        self.events_drained += events.len() as u64;
        self.record_command_trace(&events);

        let skip_frame = self.vm.as_mut().expect("vm checked above").take_skip();
        let text_frame = self.collect_text_frame();
        self.sync_tick_input();
        let (tick_preload_ms, t_after_preload) = self.run_tick_preloads(tick_started);

        self.sync_movie_overlay(u64::from(now_ms));
        self.sync_movie_audio();
        self.sync_subtitles(u64::from(now_ms));
        let t_after_movie = tick_started.elapsed();

        let (frame, tick_ms, surface, report, rendered_now, render_ms, drawable) = self.apply_text_and_render_frame(
            text_frame,
            skip_frame,
            tick_started,
            TickTimingMarks {
                t_after_movie,
                t_after_preload,
                tick_preload_ms,
                t_vm: pump.t_vm,
                before_vm: pump.before_vm,
                pump_ms: pump.pump_ms,
                commands_pumped: pump.commands_pumped,
            },
        )?;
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
            graphics_host: pump.graphics_host,
            pump_profile: pump.pump_profile,
            tick_preload_ms,
            render_ms,
            rendered: rendered_now,
            ms: tick_ms + render_ms,
            drawable,
            clock_ms: now_ms,
            lag_ms: self.last_clock_drop_ms,
            commands: u32::try_from(pump.commands_pumped).unwrap_or(u32::MAX),
            sound_decode_ms: sound_stats.tick_decode_us as f64 / 1000.0,
            sound_stream_ms: sound_stats.decode_us as f64 / 1000.0,
            sound_decodes: u32::try_from(sound_stats.full_decodes).unwrap_or(u32::MAX),
            sound_stream_frames: u32::try_from(sound_stats.decoded_frames).unwrap_or(u32::MAX),
            sound_underruns: u32::try_from(sound_stats.underruns).unwrap_or(u32::MAX),
            sound_seeks: u32::try_from(sound_stats.seeks).unwrap_or(u32::MAX),
            sound_slow_seeks: u32::try_from(sound_stats.slow_seeks).unwrap_or(u32::MAX),
        };
        self.accumulate_frame_diags(&frame);
        if !skip_frame || rendered_now {
            self.last_frame = Some(frame);
        }
        self.last_surface = Some(Arc::clone(&surface));
        self.last_report = out.clone();
        self.last_render = Some(report);
        push_history(&mut self.tick_history, tick_ms);
        push_history(&mut self.render_history, render_ms);
        Ok(RenderedFrame { surface, report: out })
    }

    fn prefetch_active_scripts(&mut self, periodic: bool) {
        if !self.renderer.prefetch_enabled() {
            return;
        }
        let mut declarations = None;
        if let Some(vm) = self.vm.as_mut() {
            vm.active_script_ids(&mut self.prefetch_scripts_scratch);
            if (periodic && (self.frame % 60 == 0 || self.prefetch_scripts_scratch != self.prefetch_scripts))
                || (!periodic && self.prefetch_scripts_scratch != self.prefetch_scripts)
            {
                std::mem::swap(&mut self.prefetch_scripts, &mut self.prefetch_scripts_scratch);
                declarations = Some(vm.prefetch_declarations(self.opts.tuning.prefetch_window));
            }
        }
        if let Some(keys) = declarations.filter(|keys| !keys.is_empty()) {
            self.renderer.prefetch_assets(&keys);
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
        if let Some(profile) = &self.graphics_profile {
            profile.graphics.borrow_mut().clear();
            if let Some(sound) = &profile.sound {
                sound.borrow_mut().clear();
            }
        }
        let composer = self.renderer.text_composer();
        std::mem::swap(composer, &mut self.command_text.borrow_mut());
        let before_vm = tick_started.elapsed();
        let chain = self
            .vm
            .as_mut()
            .ok_or_else(|| Failure::runtime("engine not started"))?
            .tick_at(now_ms, &self.timeline);
        let t_vm = tick_started.elapsed();
        std::mem::swap(composer, &mut self.command_text.borrow_mut());
        let pump_ms = t_vm.saturating_sub(before_vm).as_secs_f64() * 1000.0;
        let graphics_host = self
            .graphics_profile
            .as_ref()
            .map(|profile| Arc::new(profile.graphics.take()));
        let pump_profile = self.graphics_profile.as_ref().map(|profile| {
            Arc::new(crate::graphics_profile::PumpSample {
                scheduler: chain.profile.expect("profiled scheduler"),
                tasks_stepped: chain.tasks_stepped,
                logical_frames: chain.logical_frames,
                sound: profile.sound.as_ref().map(|costs| costs.take()),
            })
        });
        Ok(PumpOutcome {
            graphics_host,
            pump_profile,
            commands_pumped: chain.commands_pumped,
            t_vm,
            before_vm,
            pump_ms,
            main_finished: chain.main_finished,
            program_exit: chain.program_exit,
        })
    }

    fn drain_sound_stats(&mut self) -> yu_sound::DecodeStats {
        let mut sound_stats = yu_sound::DecodeStats::default();
        if let Some(sound) = &self.sound {
            let mut guard = sound.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            sound_stats = guard.take_decode_stats();
            let mut fresh = guard.take_diags();
            self.sound_diags.append(&mut fresh);
            if self.sound_diags.len() > SOUND_DIAG_CAP {
                let drop = self.sound_diags.len() / 2;
                self.sound_diags.drain(..drop);
            }
        }
        sound_stats
    }

    fn record_command_trace(&mut self, events: &[yu_model::event::VmEvent]) {
        let Some(trace) = self.command_trace.clone() else {
            return;
        };
        for event in events {
            if let yu_model::event::VmEvent::Command { script, pc, .. } = event {
                trace.record_coverage(*script, *pc);
            }
        }
        let dropped = self.vm.as_ref().map_or(0, |vm| vm.events_dropped());
        let vm_lines = self.opts.trace.command_trace_vm;
        if trace.open() {
            let rest: Vec<yu_model::event::VmEvent> = events
                .iter()
                .filter(|e| {
                    !matches!(
                        e,
                        yu_model::event::VmEvent::DomainCall {
                            domain: yu_model::event::Domain::Graphics
                                | yu_model::event::Domain::Window
                                | yu_model::event::Domain::Movie,
                            ..
                        } | yu_model::event::VmEvent::FrameEnd { .. }
                    ) && (vm_lines
                        || !matches!(
                            e,
                            yu_model::event::VmEvent::Command { .. } | yu_model::event::VmEvent::Jump { .. }
                        ))
                })
                .cloned()
                .collect();
            trace.write(yu_model::json::to_jsonl(&rest).trim_end_matches('\n'));
            if dropped != self.trace_dropped {
                trace.write(&format!(
                    "{{\"kind\":\"events_dropped\",\"frame\":{},\"dropped\":{}}}",
                    self.frame, dropped
                ));
                self.trace_dropped = dropped;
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
            self.sync_input();
        }
        if self.deferred_release.is_empty() {
            write_input_timeline(
                &mut self.timeline,
                self.frame.saturating_add(1),
                &self.held,
                &std::collections::BTreeSet::new(),
                self.cursor,
            );
        }
    }

    fn run_tick_preloads(&mut self, tick_started: Instant) -> (f64, Duration) {
        let preloads = self
            .state
            .as_ref()
            .map_or_default(|state| state.borrow_mut().take_preloads());
        if preloads.is_empty() {
            self.last_preload_ms = 0.0;
            self.last_preload_assets = 0;
            self.last_preload_errors = 0;
        } else if self.renderer.prefetch_enabled() && self.command_trace.is_none() {
            let started = Instant::now();
            self.renderer.prefetch_assets(&preloads);
            self.last_preload_ms = started.elapsed().as_secs_f64() * 1000.0;
            self.last_preload_assets = preloads.len() as u64;
            self.last_preload_errors = 0;
        } else {
            let started = Instant::now();
            let (assets, errors) = self.renderer.preload_assets(&preloads);
            self.last_preload_ms = started.elapsed().as_secs_f64() * 1000.0;
            self.last_preload_assets = assets;
            self.last_preload_errors = errors;
        }
        (self.last_preload_ms, tick_started.elapsed())
    }

    fn observe_capture(&mut self, frame: &yu_gfx::CompositorFrame, surface: &Arc<yu_render::core::Surface>) {
        if let Renderer::Wgpu { renderer, .. } = &self.renderer {
            renderer.refresh_snapshot_registry();
        }
        if let Some(bridge) = &self.capture_bridge {
            bridge.set_last_screen(Some(Arc::clone(surface)));
        }
        if let Some(bridge) = &self.capture_bridge {
            let fresh = bridge.0.borrow_mut().observe(frame);
            if !fresh.is_empty() {
                match &mut self.renderer {
                    Renderer::Wgpu { renderer, .. } => {
                        for id in fresh {
                            if let Some(surface) = renderer.read_snapshot(id) {
                                bridge
                                    .0
                                    .borrow_mut()
                                    .insert_mirror(id, surface.width, surface.height, surface.rgba);
                            }
                        }
                    }
                    Renderer::Soft(soft) => {
                        for id in fresh {
                            if let Some(surface) = soft.snapshot_surface_arc(id) {
                                bridge.0.borrow_mut().insert_mirror_surface(id, surface);
                            }
                        }
                    }
                }
            }
        }
    }
}
