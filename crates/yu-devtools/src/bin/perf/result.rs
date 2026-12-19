use super::*;

#[derive(Default)]
pub(super) struct DiagAgg {
    pub(super) severity: String,
    pub(super) count: u64,
    pub(super) sample: String,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Level {
    Info,
    Warn,
    Critical,
}

impl Level {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Level::Info => "info",
            Level::Warn => "warn",
            Level::Critical => "critical",
        }
    }
}

pub(super) struct Finding {
    pub(super) level: Level,
    pub(super) scenario: &'static str,
    pub(super) step: &'static str,
    pub(super) kind: &'static str,
    pub(super) detail: String,
}

pub(super) struct ScenarioResult {
    pub(super) name: &'static str,
    pub(super) steps: Vec<StepResult>,
    pub(super) audits: Vec<Audit>,

    pub(super) slow_frames: Vec<SlowFrame>,

    pub(super) warm_frames: Vec<SlowFrame>,
    pub(super) profiles: Vec<VmProfile>,
    pub(super) native_profiles: Vec<(&'static str, yu_vm::vm::NativeProfile)>,
    pub(super) aot: yu_vm::vm::AotStats,
    pub(super) path_intern: (u64, u64, usize),
    pub(super) opcode_hits: Vec<u64>,
    pub(super) diags: BTreeMap<String, DiagAgg>,
    pub(super) findings: Vec<Finding>,
    pub(super) labels_missing: Vec<String>,

    pub(super) times: Vec<(bool, f64)>,
    pub(super) wall_s: f64,
}

impl ScenarioResult {
    pub(super) fn new(name: &'static str) -> Self {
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

    pub(super) fn check_native_profiles(&mut self) {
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

    pub(super) fn find(&mut self, level: Level, step: &'static str, kind: &'static str, detail: String) {
        self.findings.push(Finding {
            level,
            scenario: self.name,
            step,
            kind,
            detail,
        });
    }

    pub(super) fn observe_slow(
        &mut self,
        report: &FrameReport,
        step: &'static str,
        warm: bool,
        wall_ms: f64,
        build_ms: f64,
        preload_ms: f64,
        engine: &Engine,
    ) {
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
        list.sort_by(|a, b| b.report.ms.partial_cmp(&a.report.ms).unwrap());
        list.truncate(TOP);
    }
}

pub(super) fn display_label(label: &[u8]) -> String {
    String::from_utf8_lossy(label).into_owned()
}
