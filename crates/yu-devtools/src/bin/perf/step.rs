use super::*;

#[derive(Clone, Copy)]
pub(super) struct RenderSample {
    pub(super) frame: u64,
    pub(super) render_ms: f64,
    pub(super) phases: RenderPhases,
}

#[derive(Clone)]
pub(super) struct TickSample {
    pub(super) graphics_host: Option<std::sync::Arc<yu_engine::graphics_profile::GraphicsProfile>>,
    pub(super) pump_profile: Option<std::sync::Arc<yu_engine::graphics_profile::PumpSample>>,
    pub(super) frame: u64,
    pub(super) commands: u32,
    pub(super) tick_ms: f64,
    pub(super) pump_ms: f64,
    pub(super) outside_pump_ms: f64,
    pub(super) build_ms: f64,
    pub(super) tick_preload_ms: f64,
    pub(super) sweep_ms: f64,
    pub(super) render_ms: f64,
}

impl TickSample {
    pub(super) fn new(report: &FrameReport, build_ms: f64, preload_ms: f64) -> Self {
        Self {
            graphics_host: report.graphics_host.clone(),
            pump_profile: report.pump_profile.clone(),
            frame: report.frame,
            commands: report.commands,
            tick_ms: report.tick_ms,
            pump_ms: report.pump_ms,
            outside_pump_ms: (report.tick_ms - report.pump_ms - build_ms - report.tick_preload_ms).max(0.0),
            build_ms,
            tick_preload_ms: report.tick_preload_ms,
            sweep_ms: (preload_ms - report.tick_preload_ms).max(0.0),
            render_ms: report.render_ms,
        }
    }

    pub(super) fn vm_ms(&self) -> f64 {
        self.pump_ms + self.outside_pump_ms
    }

    pub(super) fn graphics_json(&self) -> Json {
        let Some(profile) = &self.graphics_host else {
            return Json::Null;
        };
        let mut total = 0.0;
        let mut costs = Vec::new();
        for (&name, cost) in profile.iter() {
            let ms = cost.elapsed.as_secs_f64() * 1000.0;
            total += ms;
            costs.push((
                name,
                json_obj(vec![
                    ("calls", json_num(cost.calls as f64)),
                    ("items", json_num(cost.items as f64)),
                    ("ms", json_num(ms)),
                ]),
            ));
        }
        let mut fields = vec![
            ("operations", json_obj(costs)),
            ("total_ms", json_num(total)),
            ("remaining_pump_ms", json_num(self.pump_ms - total)),
        ];
        if let Some(pump) = &self.pump_profile {
            let scheduler = &pump.scheduler;
            let wait = scheduler.wait_check.as_secs_f64() * 1000.0;
            let mut sound_ms = 0.0;
            let sound = pump.sound.as_ref().map(|ops| {
                json_obj(
                    ops.iter()
                        .map(|(&name, cost)| {
                            let ms = cost.elapsed.as_secs_f64() * 1000.0;
                            sound_ms += ms;
                            (
                                name,
                                json_obj(vec![("calls", json_num(cost.calls as f64)), ("ms", json_num(ms))]),
                            )
                        })
                        .collect(),
                )
            });
            fields.extend([
                ("logical_frames", json_num(pump.logical_frames as f64)),
                ("tasks_stepped", json_num(pump.tasks_stepped as f64)),
                ("wait_checks", json_num(scheduler.wait_checks as f64)),
                ("blocked", json_num(scheduler.blocked as f64)),
                ("wait_check_ms", json_num(wait)),
                ("bursts", json_num(scheduler.bursts as f64)),
                (
                    "burst_inclusive_ms",
                    json_num(scheduler.execution.as_secs_f64() * 1000.0),
                ),
                ("sound_host", sound.unwrap_or(Json::Null)),
                ("sound_ms", json_num(sound_ms)),
                ("unattributed_ms", json_num(self.pump_ms - total - sound_ms - wait)),
            ]);
        }
        json_obj(fields)
    }
}

pub(super) struct StepStats {
    pub(super) peak_tick: Option<TickSample>,
    pub(super) rendered_frames: u32,
    pub(super) peak_render: Option<RenderSample>,
    pub(super) peak_submit: Option<RenderSample>,
    pub(super) name: &'static str,
    pub(super) warm: bool,
    pub(super) transition: bool,
    pub(super) times: Vec<f64>,
    pub(super) wall: Vec<f64>,
    pub(super) commands: u64,
    pub(super) max_commands: u32,
    pub(super) max_ops: u32,
    pub(super) max_layers: u32,
    pub(super) max_active: u32,
    pub(super) max_visible: u32,
    pub(super) max_tick: f64,
    pub(super) max_vm: f64,
    pub(super) sum_vm: f64,
    pub(super) max_build: f64,
    pub(super) max_render: f64,
    pub(super) max_preload: f64,
    pub(super) max_decode: f64,
    pub(super) sum_build: f64,
    pub(super) sum_render: f64,
    pub(super) phases: [f64; 4],
    pub(super) sum_preload: f64,
    pub(super) underruns: u64,
    pub(super) slow_seeks: u64,
    pub(super) start_frame: u64,
    pub(super) end_frame: u64,
    pub(super) movie_frames: u32,
}

impl StepStats {
    pub(super) fn new(name: &'static str, warm: bool, transition: bool, start_frame: u64) -> Self {
        Self {
            name,
            warm,
            transition,
            times: Vec::new(),
            wall: Vec::new(),
            commands: 0,
            max_commands: 0,
            max_ops: 0,
            max_layers: 0,
            max_active: 0,
            max_visible: 0,
            max_tick: 0.0,
            max_vm: 0.0,
            sum_vm: 0.0,
            max_build: 0.0,
            max_render: 0.0,
            max_preload: 0.0,
            max_decode: 0.0,
            sum_build: 0.0,
            sum_render: 0.0,
            rendered_frames: 0,
            peak_tick: None,
            peak_render: None,
            peak_submit: None,
            phases: [0.0; 4],
            sum_preload: 0.0,
            underruns: 0,
            slow_seeks: 0,
            start_frame,
            end_frame: start_frame,
            movie_frames: 0,
        }
    }

    pub(super) fn observe_render(&mut self, frame: u64, rendered: bool, render_ms: f64, phases: Option<RenderPhases>) {
        if !rendered {
            return;
        }
        self.rendered_frames += 1;
        let Some(phases) = phases else { return };
        let sample = RenderSample {
            frame,
            render_ms,
            phases,
        };
        if self.peak_render.is_none_or(|peak| render_ms > peak.render_ms) {
            self.peak_render = Some(sample);
        }
        if phases.submit_us > 0
            && self
                .peak_submit
                .is_none_or(|peak| phases.submit_us > peak.phases.submit_us)
        {
            self.peak_submit = Some(sample);
        }
        let us = [
            phases.plan_us,
            phases.encode_us,
            phases.submit_us + phases.readback_us,
            phases.tail_us,
        ];
        for (sum, value) in self.phases.iter_mut().zip(us) {
            *sum += value as f64 / 1000.0;
        }
    }

    pub(super) fn push(&mut self, report: &FrameReport, wall_ms: f64, build_ms: f64, preload_ms: f64) {
        self.times.push(report.ms);
        self.wall.push(wall_ms);
        self.commands = self.commands.saturating_add(u64::from(report.commands));
        self.max_commands = self.max_commands.max(report.commands);
        self.max_ops = self.max_ops.max(report.ops);
        self.max_layers = self.max_layers.max(report.layers);
        self.max_active = self.max_active.max(report.active_layers);
        self.max_visible = self.max_visible.max(report.visible);
        self.max_tick = self.max_tick.max(report.tick_ms);
        let sample = TickSample::new(report, build_ms, preload_ms);
        let vm_ms = sample.vm_ms();
        if self.peak_tick.as_ref().is_none_or(|peak| sample.tick_ms > peak.tick_ms) {
            self.peak_tick = Some(sample);
        }
        self.max_vm = self.max_vm.max(vm_ms);
        self.sum_vm += vm_ms;
        self.max_build = self.max_build.max(build_ms);
        self.max_render = self.max_render.max(report.render_ms);
        self.max_preload = self.max_preload.max(preload_ms);
        self.max_decode = self.max_decode.max(report.sound_decode_ms);
        self.sum_build += build_ms;
        self.sum_render += report.render_ms;
        self.sum_preload += preload_ms;
        self.underruns = self.underruns.saturating_add(u64::from(report.sound_underruns));
        self.slow_seeks = self.slow_seeks.saturating_add(u64::from(report.sound_slow_seeks));
        self.end_frame = report.frame;
    }

    pub(super) fn pct(sorted: &[f64], q: f64) -> f64 {
        if sorted.is_empty() {
            0.0
        } else {
            sorted[((sorted.len() - 1) as f64 * q) as usize]
        }
    }

    pub(super) fn finish(
        &self,
        glyph0: GlyphSnap,
        glyph1: GlyphSnap,
        varact0: VaractSnap,
        varact1: VaractSnap,
    ) -> StepResult {
        let mut sorted = self.times.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let n = sorted.len().max(1) as f64;
        let mean = self.times.iter().sum::<f64>() / n;
        let mut wall = self.wall.clone();
        wall.sort_by(|a, b| a.partial_cmp(b).unwrap());

        let drift = if self.times.len() >= 180 {
            let third = self.times.len() / 3;
            let mut head = self.times[..third].to_vec();
            let mut tail = self.times[self.times.len() - third..].to_vec();
            head.sort_by(|a, b| a.partial_cmp(b).unwrap());
            tail.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let h = Self::pct(&head, 0.5);
            let t = Self::pct(&tail, 0.5);
            if h > 0.01 { t / h } else { 1.0 }
        } else {
            1.0
        };
        StepResult {
            name: self.name,
            warm: self.warm,
            transition: self.transition,
            frames: self.times.len() as u32,
            p50_ms: Self::pct(&sorted, 0.5),
            p90_ms: Self::pct(&sorted, 0.9),
            p99_ms: Self::pct(&sorted, 0.99),
            max_ms: sorted.last().copied().unwrap_or(0.0),
            mean_ms: mean,
            wall_p99_ms: Self::pct(&wall, 0.99),
            wall_max_ms: wall.last().copied().unwrap_or(0.0),
            commands: self.commands,
            max_commands: self.max_commands,
            max_ops: self.max_ops,
            max_layers: self.max_layers,
            max_active: self.max_active,
            max_visible: self.max_visible,
            max_tick_ms: self.max_tick,
            max_vm_ms: self.max_vm,
            mean_vm_ms: self.sum_vm / n,
            max_build_ms: self.max_build,
            mean_build_ms: self.sum_build / n,
            max_render_ms: self.max_render,
            mean_render_ms: self.sum_render / n,
            mean_phase_ms: self.phases.map(|sum| sum / n),
            rendered_frames: self.rendered_frames,
            peak_tick: self.peak_tick.clone(),
            peak_render: self.peak_render,
            peak_submit: self.peak_submit,
            max_preload_ms: self.max_preload,
            mean_preload_ms: self.sum_preload / n,
            max_sound_decode_ms: self.max_decode,
            underruns: self.underruns,
            slow_seeks: self.slow_seeks,
            glyph_misses: glyph1.misses.saturating_sub(glyph0.misses),
            glyph_insertions: glyph1.insertions.saturating_sub(glyph0.insertions),
            glyph_evictions: glyph1.evictions.saturating_sub(glyph0.evictions),
            glyph_entries: glyph1.entries,
            varact_ops: varact1.ops.saturating_sub(varact0.ops),
            varact_bytes: varact1.bytes.saturating_sub(varact0.bytes),
            drift,
            start_frame: self.start_frame,
            end_frame: self.end_frame,
            movie_frames: self.movie_frames,
        }
    }
}

pub(super) struct StepResult {
    pub(super) peak_tick: Option<TickSample>,
    pub(super) name: &'static str,
    pub(super) warm: bool,
    pub(super) transition: bool,
    pub(super) frames: u32,
    pub(super) p50_ms: f64,
    pub(super) p90_ms: f64,
    pub(super) p99_ms: f64,
    pub(super) max_ms: f64,
    pub(super) mean_ms: f64,
    pub(super) wall_p99_ms: f64,
    pub(super) wall_max_ms: f64,
    pub(super) commands: u64,
    pub(super) max_commands: u32,
    pub(super) max_ops: u32,
    pub(super) max_layers: u32,
    pub(super) max_active: u32,
    pub(super) max_visible: u32,
    pub(super) max_tick_ms: f64,
    pub(super) max_vm_ms: f64,
    pub(super) mean_vm_ms: f64,
    pub(super) max_build_ms: f64,
    pub(super) mean_build_ms: f64,
    pub(super) max_render_ms: f64,
    pub(super) mean_render_ms: f64,
    pub(super) mean_phase_ms: [f64; 4],
    pub(super) rendered_frames: u32,
    pub(super) peak_render: Option<RenderSample>,
    pub(super) peak_submit: Option<RenderSample>,
    pub(super) max_preload_ms: f64,
    pub(super) mean_preload_ms: f64,
    pub(super) max_sound_decode_ms: f64,
    pub(super) underruns: u64,
    pub(super) slow_seeks: u64,
    pub(super) glyph_misses: u64,
    pub(super) glyph_insertions: u64,
    pub(super) glyph_evictions: u64,
    pub(super) glyph_entries: usize,
    pub(super) varact_ops: u64,
    pub(super) varact_bytes: u64,
    pub(super) drift: f64,
    pub(super) start_frame: u64,
    pub(super) end_frame: u64,
    pub(super) movie_frames: u32,
}

pub(super) struct Audit {
    pub(super) name: &'static str,
    pub(super) anchor: Option<&'static str>,
    pub(super) frame: u64,
    pub(super) layers: u32,
    pub(super) nodes: usize,
    pub(super) ops: u32,
    pub(super) active: u32,
    pub(super) visible: u32,
    pub(super) tasks: usize,
    pub(super) resident_bytes: usize,
    pub(super) evicted: u64,
    pub(super) textures: usize,
    pub(super) image_log: usize,
    pub(super) copy_log: usize,
    pub(super) position: Option<String>,
}

pub(super) struct SlowFrame {
    pub(super) report: FrameReport,
    pub(super) step: &'static str,
    pub(super) warm: bool,
    pub(super) wall_ms: f64,
    pub(super) build_ms: f64,
    pub(super) preload_ms: f64,
    pub(super) position: Option<String>,
    pub(super) op_summary: Option<FrameOpSummary>,
}

pub(super) struct VmProfile {
    pub(super) step: &'static str,
    pub(super) total_ns: u64,
    pub(super) rows: Vec<(String, u64, u64)>,

    pub(super) sites: Vec<(String, u32, u32, u64)>,
}
