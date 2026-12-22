use yu_engine::engine::Engine;
use yu_engine::engine::FrameReport;
use yu_render::core::RenderPhases;

use crate::perf::result::StepResult;
use crate::perf::sample::RenderSample;
use crate::perf::sample::TickSample;

pub struct StepStats {
    pub peak_tick: Option<TickSample>,
    pub rendered_frames: u32,
    pub peak_render: Option<RenderSample>,
    pub peak_submit: Option<RenderSample>,
    pub name: &'static str,
    pub warm: bool,
    pub transition: bool,
    pub times: Vec<f64>,
    pub wall: Vec<f64>,
    pub commands: u64,
    pub max_commands: u32,
    pub max_ops: u32,
    pub max_layers: u32,
    pub max_active: u32,
    pub max_visible: u32,
    pub max_tick: f64,
    pub max_vm: f64,
    pub sum_vm: f64,
    pub max_build: f64,
    pub max_render: f64,
    pub max_preload: f64,
    pub max_decode: f64,
    pub sum_build: f64,
    pub sum_render: f64,
    pub phases: [f64; 4],
    pub sum_preload: f64,
    pub underruns: u64,
    pub slow_seeks: u64,
    pub start_frame: u64,
    pub end_frame: u64,
    pub movie_frames: u32,
}

impl StepStats {
    pub fn new(name: &'static str, warm: bool, transition: bool, start_frame: u64) -> Self {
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

    pub fn observe_render(&mut self, frame: u64, rendered: bool, render_ms: f64, phases: Option<RenderPhases>) {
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
        if phases.timing.submit_us > 0
            && self
                .peak_submit
                .is_none_or(|peak| phases.timing.submit_us > peak.phases.timing.submit_us)
        {
            self.peak_submit = Some(sample);
        }
        let us = [
            phases.timing.plan_us,
            phases.timing.encode_us,
            phases.timing.submit_us + phases.timing.readback_us,
            phases.timing.tail_us,
        ];
        for (sum, value) in self.phases.iter_mut().zip(us) {
            *sum += value as f64 / 1000.0;
        }
    }

    pub fn push(&mut self, report: &FrameReport, wall_ms: f64, build_ms: f64, preload_ms: f64) {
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

    pub fn pct(sorted: &[f64], q: f64) -> f64 {
        if sorted.is_empty() {
            0.0
        } else {
            sorted[((sorted.len() - 1) as f64 * q) as usize]
        }
    }

    pub fn finish(&self, glyph0: GlyphSnap, glyph1: GlyphSnap, varact0: VaractSnap, varact1: VaractSnap) -> StepResult {
        let mut sorted = self.times.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let n = sorted.len().max(1) as f64;
        let mean = self.times.iter().sum::<f64>() / n;
        let mut wall = self.wall.clone();
        wall.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        let drift = if self.times.len() >= 180 {
            let third = self.times.len() / 3;
            let mut head = self.times[..third].to_vec();
            let mut tail = self.times[self.times.len() - third..].to_vec();
            head.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            tail.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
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

#[derive(Clone, Copy, Default)]
pub struct GlyphSnap {
    pub misses: u64,
    pub insertions: u64,
    pub evictions: u64,
    pub entries: usize,
}

#[derive(Clone, Copy, Default)]
pub struct VaractSnap {
    pub ops: u64,
    pub bytes: u64,
}

pub(super) fn glyph_snap(engine: &Engine) -> GlyphSnap {
    engine
        .glyph_cache_stats()
        .map_or_else(GlyphSnap::default, |stats| GlyphSnap {
            misses: stats.misses,
            insertions: stats.insertions,
            evictions: stats.evictions,
            entries: stats.entries,
        })
}

pub(super) fn varact_snap(engine: &Engine) -> VaractSnap {
    let Some(stats) = engine.varact_op_stats() else {
        return VaractSnap::default();
    };
    VaractSnap {
        ops: stats.ops.iter().sum(),
        bytes: stats.bytes,
    }
}
