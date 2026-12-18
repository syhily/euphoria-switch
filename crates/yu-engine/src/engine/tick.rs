use super::*;
impl Engine {
    pub fn tick(&mut self) -> CliResult<RenderedFrame> {
        let now_ms = (self.frame as u32).saturating_mul(self.opts.frame_ms());
        self.last_clock_drop_ms = 0;

        if let Some(vm) = self.vm.as_mut() {
            vm.set_live_clock(None);
        }
        self.tick_inner(now_ms, 0)
    }

    pub fn tick_realtime(&mut self) -> CliResult<RenderedFrame> {
        self.tick_realtime_at(Instant::now())
    }

    pub fn tick_realtime_at(&mut self, now: Instant) -> CliResult<RenderedFrame> {
        let (now_ms, delta_ms, dropped_ms) = self.clock.advance(now);
        self.last_clock_drop_ms = dropped_ms;
        if dropped_ms > 0
            && (self.clock.dropped_frames <= 3 || self.clock.dropped_frames % 600 == 0)
        {
            log::warn!(
                target: "yu-cli::engine",
                "[clock] explicit max_step cap dropped {dropped_ms}ms this frame; {}ms / {} frames total —— \
                 this path lets animation fall behind real time; debug only",
                self.clock.dropped_total_ms,
                self.clock.dropped_frames
            );
        }

        if let Some(vm) = self.vm.as_mut() {
            vm.set_live_clock(Some(HostClock::new(now, now_ms)));
        }
        let result = self.tick_inner(now_ms, delta_ms);
        self.timeline.prune_before(self.frame);
        result
    }

    pub fn reset_realtime_clock(&mut self) {
        self.clock.reset(Instant::now());
    }

    pub fn set_max_step_ms(&mut self, ms: u32) {
        self.clock.cap_ms = Some(ms.max(1));
    }

    pub fn clear_max_step_ms(&mut self) {
        self.clock.cap_ms = None;
    }

    pub fn max_step_ms(&self) -> u32 {
        self.clock.cap_ms.unwrap_or(0)
    }

    pub fn clock_dropped_ms(&self) -> u64 {
        self.clock.dropped_total_ms
    }

    pub fn set_pump_cap(&mut self, cap: Option<usize>) {
        if let Some(vm) = self.vm.as_mut() {
            vm.set_pump_cap(cap);
        }
    }

    pub(crate) fn tick_inner(
        &mut self,
        now_ms: u32,
        _audio_delta_ms: u32,
    ) -> CliResult<RenderedFrame> {
        let vm = self
            .vm
            .as_mut()
            .ok_or_else(|| Failure::runtime("engine not started"))?;
        let tick_started = Instant::now();

        if self.renderer.prefetch_enabled() {
            vm.active_script_ids(&mut self.prefetch_scripts_scratch);
            if self.frame % 60 == 0 || self.prefetch_scripts_scratch != self.prefetch_scripts {
                std::mem::swap(
                    &mut self.prefetch_scripts,
                    &mut self.prefetch_scripts_scratch,
                );
                let keys = vm.prefetch_declarations(self.opts.tuning.prefetch_window);
                if !keys.is_empty() {
                    let queued = self.renderer.prefetch_assets(&keys);
                    if queued > 0 && self.opts.tuning.asset_timing {
                        log::warn!(
                            target: "yu-engine",
                            "[prefetch] frame={} candidates={} queued={}",
                            self.frame.wrapping_add(1),
                            keys.len(),
                            queued
                        );
                    }
                }
            }
        }

        {
            let layer = vm.text_layer_id().to_vec();
            let size = self.state.as_ref().and_then(|state| {
                if layer.is_empty() {
                    None
                } else {
                    state.borrow().text_layer_surface(&layer)
                }
            });
            vm.set_text_window(size);
        }
        if let Some(profile) = &self.graphics_profile {
            profile.graphics.borrow_mut().clear();
            if let Some(sound) = &profile.sound {
                sound.borrow_mut().clear();
            }
        }
        let composer = self.renderer.text_composer();
        std::mem::swap(composer, &mut self.command_text.borrow_mut());
        let before_vm = tick_started.elapsed();
        let chain = vm.tick_at(now_ms, &self.timeline);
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
        if self.renderer.prefetch_enabled() {
            vm.active_script_ids(&mut self.prefetch_scripts_scratch);
            if self.prefetch_scripts_scratch != self.prefetch_scripts {
                std::mem::swap(
                    &mut self.prefetch_scripts,
                    &mut self.prefetch_scripts_scratch,
                );
                let keys = vm.prefetch_declarations(self.opts.tuning.prefetch_window);
                if !keys.is_empty() {
                    let queued = self.renderer.prefetch_assets(&keys);
                    if queued > 0 && self.opts.tuning.asset_timing {
                        log::warn!(
                            target: "yu-engine",
                            "[prefetch] frame={} candidates={} queued={}",
                            self.frame.wrapping_add(1),
                            keys.len(),
                            queued
                        );
                    }
                }
            }
        }
        let commands_pumped = chain.commands_pumped;
        self.main_finished |= chain.main_finished;
        if let Some(exit) = chain.program_exit {
            self.main_finished = true;
            self.restart_requested = exit.restart;
            self.exited = true;
        }
        let mut sound_stats = yu_sound::DecodeStats::default();
        if let Some(sound) = &self.sound {
            let mut guard = sound
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            sound_stats = guard.take_decode_stats();
            let mut fresh = guard.take_diags();
            self.sound_diags.append(&mut fresh);
            if self.sound_diags.len() > SOUND_DIAG_CAP {
                let drop = self.sound_diags.len() / 2;
                self.sound_diags.drain(..drop);
                self.sound_diags_dropped += drop as u64;
            }
        }
        self.frame = self.frame.saturating_add(1);

        let events = vm.take_events();
        self.events_drained += events.len() as u64;
        if let Some(trace) = self.command_trace.clone() {
            for event in &events {
                if let yu_vm::event::VmEvent::Command { script, pc, .. } = event {
                    trace.record_coverage(*script, *pc);
                }
            }
            let dropped = vm.events_dropped();
            let vm_lines = std::env::var_os("EUPHORIA_COMMAND_TRACE_VM").is_some();
            if trace.open() {
                let rest: Vec<yu_vm::event::VmEvent> = events
                    .iter()
                    .filter(|e| {
                        !matches!(
                            e,
                            yu_vm::event::VmEvent::DomainCall {
                                domain: yu_vm::event::Domain::Graphics
                                    | yu_vm::event::Domain::Window
                                    | yu_vm::event::Domain::Movie,
                                ..
                            } | yu_vm::event::VmEvent::FrameEnd { .. }
                        ) && (vm_lines
                            || !matches!(
                                e,
                                yu_vm::event::VmEvent::Command { .. }
                                    | yu_vm::event::VmEvent::Jump { .. }
                            ))
                    })
                    .cloned()
                    .collect();
                let _ = trace.write(yu_vm::json::to_jsonl(&rest).trim_end_matches('\n'));
                if dropped != self.trace_dropped {
                    trace.write(&format!(
                        "{{\"kind\":\"events_dropped\",\"frame\":{},\"dropped\":{}}}",
                        self.frame, dropped
                    ));
                    self.trace_dropped = dropped;
                }
            }
        }
        let skip_frame = vm.take_skip();

        let text_frame = if vm.text_output_mode() == 1 {
            let same = vm.text_layer_id() == self.text_layer_seq.as_slice()
                && vm.text_page_clear_seq() == self.text_page_seq;
            let since = if same { self.text_applied } else { 0 };
            let frame = vm.text_frame(since);
            self.text_applied = frame.total_steps;
            self.text_page_seq = frame.page_clear_seq;
            self.text_layer_seq = frame.layer_id.clone();
            Some(frame)
        } else {
            None
        };

        let warp = vm.input_state_mut().take_cursor_warp();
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

        let preloads = self
            .state
            .as_ref()
            .map(|state| state.borrow_mut().take_preloads())
            .unwrap_or_default();
        if preloads.is_empty() {
            self.last_preload_ms = 0.0;
            self.last_preload_assets = 0;
            self.last_preload_errors = 0;
        } else if self.renderer.prefetch_enabled() && self.command_trace.is_none() {
            let started = Instant::now();
            let queued = self.renderer.prefetch_assets(&preloads);
            self.last_preload_ms = started.elapsed().as_secs_f64() * 1000.0;
            self.last_preload_assets = preloads.len() as u64;
            self.last_preload_errors = 0;
            if self.opts.tuning.asset_timing {
                log::warn!(
                    target: "yu-engine",
                    "[preload] frame={} async declared={} queued={} submit_ms={:.1}",
                    self.frame.wrapping_add(1),
                    preloads.len(),
                    queued,
                    self.last_preload_ms
                );
            }
        } else {
            let started = Instant::now();
            let (assets, errors) = self.renderer.preload_assets(&preloads);
            self.last_preload_ms = started.elapsed().as_secs_f64() * 1000.0;
            self.last_preload_assets = assets;
            self.last_preload_errors = errors;
            if self.opts.tuning.asset_timing {
                log::warn!(
                    target: "yu-engine",
                    "[preload] frame={} assets={} errors={} ms={:.1}",
                    self.frame.wrapping_add(1),
                    assets,
                    errors,
                    self.last_preload_ms
                );
            }
        }
        let tick_preload_ms = self.last_preload_ms;
        let t_after_preload = tick_started.elapsed();
        self.sync_movie_overlay(u64::from(now_ms));
        self.sync_movie_audio();
        self.sync_subtitles(u64::from(now_ms));

        let t_after_movie = tick_started.elapsed();

        {
            let state = self
                .state
                .as_ref()
                .ok_or_else(|| Failure::runtime("engine not started"))?;
            let mut gfx = state.borrow_mut();
            match text_frame {
                Some(frame) => {
                    gfx.apply_text_frame(&frame);
                }
                None => {
                    gfx.clear_text_pending();
                }
            }
        }
        let t_after_text = tick_started.elapsed();
        let build_started = Instant::now();
        let frame = self
            .state
            .as_ref()
            .ok_or_else(|| Failure::runtime("engine not started"))?
            .borrow()
            .frame();
        self.last_frame_build_ms = build_started.elapsed().as_secs_f64() * 1000.0;
        let tick_ms = tick_started.elapsed().as_secs_f64() * 1000.0;
        if self.opts.tuning.tick_split && tick_ms >= 8.0 {
            log::warn!(
                target: "yu-kernel",
                "[ticksplit] frame={} total={:.1}ms setup={:.1} pump={:.1} post={:.1} preload={:.1} movie={:.1} text={:.1} build={:.1} cmds={}",
                self.frame,
                tick_ms,
                before_vm.as_secs_f64() * 1e3,
                pump_ms,
                ((t_after_preload - t_vm).as_secs_f64() * 1e3 - tick_preload_ms).max(0.0),
                tick_preload_ms,
                (t_after_movie - t_after_preload).as_secs_f64() * 1e3,
                (t_after_text - t_after_movie).as_secs_f64() * 1e3,
                self.last_frame_build_ms,
                commands_pumped
            );
        }
        let drawable = frame_has_drawable_output(&frame);

        let unchanged = self
            .last_frame
            .as_ref()
            .is_some_and(|previous| frame.same_output(previous));
        let will_render = ((self.opts.render && !unchanged) || self.last_render_out.is_none())
            && (!skip_frame || self.last_render_out.is_none());

        if will_render {
            let sweep_started = Instant::now();
            let mut missing_assets: Vec<Vec<u8>> = Vec::new();
            {
                let mut seen: std::collections::BTreeSet<&[u8]> = std::collections::BTreeSet::new();
                for layer in &frame.layers {
                    if let TextureRef::Asset(key) = &layer.texture {
                        if !self.renderer.asset_cached(key) && seen.insert(key.as_slice()) {
                            missing_assets.push(key.clone());
                        }
                    }
                }
                for draw in frame.text_draws.iter() {
                    let Some(image) = &draw.image else { continue };
                    if !self.renderer.asset_cached(&image.asset)
                        && seen.insert(image.asset.as_slice())
                    {
                        missing_assets.push(image.asset.clone());
                    }
                }
            }
            if !missing_assets.is_empty() {
                let (assets, errors) = self.renderer.preload_assets(&missing_assets);
                let ms = sweep_started.elapsed().as_secs_f64() * 1000.0;
                self.last_preload_ms += ms;
                self.last_preload_assets += assets;
                self.last_preload_errors += errors;
                if self.opts.tuning.asset_timing {
                    log::warn!(
                        target: "yu-engine",
                        "[preload] frame={} sweep={} errors={} ms={:.1}",
                        self.frame.wrapping_add(1),
                        assets,
                        errors,
                        ms
                    );
                }
            }
        }

        let render_started = Instant::now();

        let (surface, report, screen, rendered_now) = if will_render {
            let out = self.renderer.render(&frame)?;
            self.last_render_out = Some(out.clone());
            (out.0, out.1, out.2, true)
        } else {
            (
                self.last_render_out
                    .as_ref()
                    .map(|out| out.0.clone())
                    .ok_or_else(|| Failure::runtime("no cached render output"))?,
                self.last_render_out
                    .as_ref()
                    .map(|out| Arc::clone(&out.1))
                    .ok_or_else(|| Failure::runtime("no cached render output"))?,
                self.last_render_out.as_ref().and_then(|out| out.2.clone()),
                false,
            )
        };

        if let Some(state) = &self.state {
            if rendered_now && self.renderer.is_wgpu() {
                state.borrow().commit_baked(&report.failed_targets);
            } else if !skip_frame {
                state.borrow().discard_baked();
            }
        }
        if let Some(trace) = self.command_trace.clone() {
            if let Some(frame) = trace.take_pending_snapshot() {
                if let Some(state) = &self.state {
                    let snapshot = state.borrow().trace_snapshot();
                    trace.write_snapshot(frame, &snapshot);
                }
            }
        }
        write_frame_digest(&mut self.frame_digest, self.frame, &surface);
        self.write_vm_digest(self.frame);
        if let Some(dir) = &self.frame_dump_dir {
            dump_frame_surface(
                dir,
                self.frame_dump_frames.as_ref(),
                self.frame_dump_all,
                self.frame,
                &surface,
            );
        }
        self.last_screen = screen;
        let render_ms = render_started.elapsed().as_secs_f64() * 1000.0;
        if let Renderer::Wgpu { renderer, .. } = &self.renderer {
            renderer.refresh_snapshot_registry();
        }

        if let Some(bridge) = &self.capture_bridge {
            bridge.set_last_screen(Some(Arc::clone(&surface)));
        }

        let capture_started = Instant::now();
        if let Some(bridge) = &self.capture_bridge {
            let fresh = bridge.0.borrow_mut().observe(&frame);
            if !fresh.is_empty() {
                match &mut self.renderer {
                    Renderer::Wgpu { renderer, .. } => {
                        for id in fresh {
                            if let Some(surface) = renderer.read_snapshot(id) {
                                bridge.0.borrow_mut().insert_mirror(
                                    id,
                                    surface.width,
                                    surface.height,
                                    surface.rgba,
                                );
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
        self.last_capture_ms = capture_started.elapsed().as_secs_f64() * 1000.0;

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
            pump_ms,
            graphics_host,
            pump_profile,
            tick_preload_ms,
            render_ms,
            rendered: rendered_now,
            ms: tick_ms + render_ms,
            drawable,
            clock_ms: now_ms,
            lag_ms: self.last_clock_drop_ms,
            commands: u32::try_from(commands_pumped).unwrap_or(u32::MAX),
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
        Ok(RenderedFrame {
            surface,
            report: out,
        })
    }

    pub fn set_timeline(&mut self, timeline: InputTimeline) {
        self.timeline = timeline;
        self.held.clear();
        self.pressed_for.clear();
        self.deferred_release.clear();
        self.pulses.clear();
    }
}
