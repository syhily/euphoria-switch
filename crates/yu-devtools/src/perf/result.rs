use std::collections::BTreeMap;

use yu_engine::engine::Engine;
use yu_engine::engine::FrameOpSummary;
use yu_engine::engine::FrameReport;

use crate::perf::sample::RenderSample;
use crate::perf::sample::TickSample;

pub struct SlowObservation<'p> {
    pub step: &'static str,
    pub warm: bool,
    pub wall_ms: f64,
    pub build_ms: f64,
    pub preload_ms: f64,
    pub engine: &'p Engine,
}

pub struct StepResult {
    pub peak_tick: Option<TickSample>,
    pub name: &'static str,
    pub warm: bool,
    pub transition: bool,
    pub frames: u32,
    pub p50_ms: f64,
    pub p90_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
    pub mean_ms: f64,
    pub wall_p99_ms: f64,
    pub wall_max_ms: f64,
    pub commands: u64,
    pub max_commands: u32,
    pub max_ops: u32,
    pub max_layers: u32,
    pub max_active: u32,
    pub max_visible: u32,
    pub max_tick_ms: f64,
    pub max_vm_ms: f64,
    pub mean_vm_ms: f64,
    pub max_build_ms: f64,
    pub mean_build_ms: f64,
    pub max_render_ms: f64,
    pub mean_render_ms: f64,
    pub mean_phase_ms: [f64; 4],
    pub rendered_frames: u32,
    pub peak_render: Option<RenderSample>,
    pub peak_submit: Option<RenderSample>,
    pub max_preload_ms: f64,
    pub mean_preload_ms: f64,
    pub max_sound_decode_ms: f64,
    pub underruns: u64,
    pub slow_seeks: u64,
    pub glyph_misses: u64,
    pub glyph_insertions: u64,
    pub glyph_evictions: u64,
    pub glyph_entries: usize,
    pub varact_ops: u64,
    pub varact_bytes: u64,
    pub drift: f64,
    pub start_frame: u64,
    pub end_frame: u64,
    pub movie_frames: u32,
}

pub struct Audit {
    pub name: &'static str,
    pub anchor: Option<&'static str>,
    pub frame: u64,
    pub layers: u32,
    pub nodes: usize,
    pub ops: u32,
    pub active: u32,
    pub visible: u32,
    pub tasks: usize,
    pub resident_bytes: usize,
    pub evicted: u64,
    pub textures: usize,
    pub image_log: usize,
    pub copy_log: usize,
    pub position: Option<String>,
}

pub struct SlowFrame {
    pub report: FrameReport,
    pub step: &'static str,
    pub warm: bool,
    pub wall_ms: f64,
    pub build_ms: f64,
    pub preload_ms: f64,
    pub position: Option<String>,
    pub op_summary: Option<FrameOpSummary>,
}

pub struct VmProfile {
    pub step: &'static str,
    pub total_ns: u64,
    pub rows: Vec<(String, u64, u64)>,
    pub sites: Vec<(String, u32, u32, u64)>,
}

#[derive(Default)]
pub struct DiagAgg {
    pub severity: String,
    pub count: u64,
    pub sample: String,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Info,
    Warn,
    Critical,
}

pub struct Finding {
    pub level: Level,
    pub scenario: &'static str,
    pub step: &'static str,
    pub kind: &'static str,
    pub detail: String,
}

pub struct ScenarioResult {
    pub name: &'static str,
    pub steps: Vec<StepResult>,
    pub audits: Vec<Audit>,
    pub slow_frames: Vec<SlowFrame>,
    pub warm_frames: Vec<SlowFrame>,
    pub profiles: Vec<VmProfile>,
    pub native_profiles: Vec<(&'static str, yu_vm::vm::NativeProfile)>,
    pub aot: yu_vm::vm::AotStats,
    pub path_intern: (u64, u64, usize),
    pub opcode_hits: Vec<u64>,
    pub diags: BTreeMap<String, DiagAgg>,
    pub findings: Vec<Finding>,
    pub labels_missing: Vec<String>,
    pub times: Vec<(bool, f64)>,
    pub wall_s: f64,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Info => "info",
            Level::Warn => "warn",
            Level::Critical => "critical",
        }
    }
}

impl ScenarioResult {
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            steps: Vec::new(),
            audits: Vec::new(),
            slow_frames: Vec::new(),
            warm_frames: Vec::new(),
            profiles: Vec::new(),
            native_profiles: Vec::new(),
            aot: Default::default(),
            path_intern: Default::default(),
            opcode_hits: Vec::new(),
            diags: BTreeMap::new(),
            findings: Vec::new(),
            labels_missing: Vec::new(),
            times: Vec::new(),
            wall_s: 0.0,
        }
    }

    pub fn check_native_profiles(&mut self) {
        let (mut blocks, mut chains) = (0, 0);
        for (step, p) in &self.native_profiles {
            let hits = p.blocks.values().sum::<u64>();
            let exits = p.exits.values().sum::<u64>();
            let edges = p.edges.values().sum::<u64>();
            let lengths = p.lengths.values().sum::<u64>();
            let weighted = p.lengths.iter().map(|(len, count)| *len as u64 * count).sum::<u64>();
            if hits != edges + exits || exits != lengths || hits != weighted {
                self.find(
                    Level::Critical,
                    step,
                    "native-accounting",
                    format!(
                        "{hits} blocks, {edges} edges, {exits} exits, {lengths} lengths covering {weighted} blocks"
                    ),
                );
                return;
            }
            blocks += hits;
            chains += exits;
        }
        if (blocks, chains) != (self.aot.native_blocks, self.aot.native_chains) {
            self.find(
                Level::Critical,
                "scenario",
                "native-accounting",
                format!("profile: {blocks} blocks, {chains} chains; VM: {:?}", self.aot),
            );
        }
    }

    pub fn find(&mut self, level: Level, step: &'static str, kind: &'static str, detail: String) {
        self.findings.push(Finding {
            level,
            scenario: self.name,
            step,
            kind,
            detail,
        });
    }

    pub fn observe_slow(&mut self, report: &FrameReport, params: SlowObservation<'_>) {
        let SlowObservation {
            step,
            warm,
            wall_ms,
            build_ms,
            preload_ms,
            engine,
        } = params;
        const TOP: usize = 6;
        let list = if warm {
            &mut self.warm_frames
        } else {
            &mut self.slow_frames
        };
        if list.len() >= TOP && report.ms <= list.last().map_or(0.0, |f| f.report.ms) {
            return;
        }
        let position = engine
            .current_position()
            .map(|(script, pc, task)| format!("{script}@{pc} [{task}]"));
        let op_summary = engine.frame_op_summary(6);
        list.push(SlowFrame {
            report: report.clone(),
            step,
            warm,
            wall_ms,
            build_ms,
            preload_ms,
            position,
            op_summary,
        });
        list.sort_by(|a, b| {
            b.report
                .ms
                .partial_cmp(&a.report.ms)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        list.truncate(TOP);
    }
}

pub(super) fn display_label(label: &[u8]) -> String {
    String::from_utf8_lossy(label).into_owned()
}
