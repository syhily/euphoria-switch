mod scheduler;
pub use scheduler::Scheduler;
mod pump;
use pump::pump_node;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use yu_diag::Boundary;

use crate::{code, diag};

pub type TaskId = String;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskView {
    pub id: TaskId,
    pub script_id: u32,
    pub pc: u32,

    pub enabled: bool,

    pub active: bool,
    pub priority: i64,
    pub finished: bool,
    pub main: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepOutcome {
    Continue,

    Yield,

    TextYield,

    Finish,

    ExitProgram { restart: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProgramExit {
    pub restart: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    RequestExtraFrame,

    SpawnTask(TaskSeed),

    SetEnabled(TaskId, bool),

    SetActive(TaskId, bool),

    FinishTask(TaskId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskSeed {
    pub id: TaskId,

    pub script_id: u32,

    pub pc: u32,

    pub enabled: bool,

    pub active: bool,

    pub priority: i64,

    pub main: bool,
}

impl TaskSeed {
    pub fn main(script_id: u32, pc: u32) -> Self {
        Self {
            id: MAIN_TASK_ID.to_string(),
            script_id,
            pc,
            enabled: true,

            active: true,

            priority: 100,
            main: true,
        }
    }
}

pub const MAIN_TASK_ID: &str = "SYSTEM";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskNode {
    pub id: TaskId,
    pub main: bool,
    pub script_id: u32,
    pub pc: u32,

    pub wait_frames: u32,

    pub deadline_ms: Option<u32>,

    pub enabled: bool,

    pub active: bool,

    pub priority: i64,

    pub finished: bool,

    pub text_rest: bool,

    pub last_frame: u64,

    pub seq: u64,

    pub steps: u64,
}

impl TaskNode {
    fn from_seed(seed: TaskSeed, seq: u64) -> Self {
        Self {
            id: seed.id,
            main: seed.main,
            script_id: seed.script_id,
            pc: seed.pc,
            wait_frames: 0,
            deadline_ms: None,
            enabled: seed.enabled,
            active: seed.active,
            priority: seed.priority,
            finished: false,
            text_rest: false,
            last_frame: 0,
            seq,
            steps: 0,
        }
    }

    fn reconfigure(&mut self, seed: TaskSeed) {
        self.script_id = seed.script_id;
        self.pc = seed.pc;
        self.wait_frames = 0;
        self.deadline_ms = None;
        self.enabled = seed.enabled;
        self.active = seed.active;
        self.priority = seed.priority;
        self.finished = false;
        self.text_rest = false;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PumpProfile {
    pub wait_checks: u64,
    pub blocked: u64,
    pub wait_check: Duration,
    pub bursts: u64,
    pub execution: Duration,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChainReport {
    pub profile: Option<PumpProfile>,
    pub logical_frames: u32,
    pub tasks_stepped: u64,
    pub commands_pumped: u64,

    pub errors: Vec<String>,
    pub main_finished: bool,

    pub program_exit: Option<ProgramExit>,
}

pub trait TaskExecutor {
    fn begin_logical_frame(&mut self, _frame: u64) {}

    fn end_logical_frame(&mut self, _frame: u64) {}

    fn step_command(&mut self, task: &mut TaskNode) -> Result<StepOutcome, String>;

    fn step_burst(
        &mut self,
        task: &mut TaskNode,
        limit: usize,
    ) -> (usize, Result<StepOutcome, String>) {
        let _ = limit;
        (1, self.step_command(task))
    }

    fn sync_task_view(&mut self, _view: Vec<TaskView>) {}

    fn drain_effects(&mut self) -> Vec<Effect> {
        Vec::new()
    }

    fn task_removed(&mut self, _id: &str) {}

    fn text_advance_requested(&self) -> bool {
        false
    }

    fn text_auto_mode(&self) -> bool {
        false
    }

    fn consume_text_clear_request(&mut self) {}

    fn text_reveal_complete(&self) -> bool {
        false
    }

    fn dialog_pending(&self, _task: &str) -> bool {
        false
    }
}

fn insert_sorted(nodes: &mut Vec<TaskNode>, node: TaskNode) -> usize {
    let pos = nodes
        .iter()
        .position(|n| {
            n.priority < node.priority || (n.priority == node.priority && n.seq < node.seq)
        })
        .unwrap_or(nodes.len());
    nodes.insert(pos, node);
    pos
}

fn sort_nodes(nodes: &mut [TaskNode]) {
    nodes.sort_by(|a, b| b.priority.cmp(&a.priority).then_with(|| b.seq.cmp(&a.seq)));
}

fn view_of(nodes: &[TaskNode], pending: &[TaskNode]) -> Vec<TaskView> {
    nodes
        .iter()
        .chain(pending.iter())
        .map(|n| TaskView {
            id: n.id.clone(),
            script_id: n.script_id,
            pc: n.pc,
            enabled: n.enabled,
            active: n.active,
            priority: n.priority,
            finished: n.finished,
            main: n.main,
        })
        .collect()
}

struct PumpCtx {
    cap: Option<usize>,
    extra: bool,
    pending: Vec<TaskNode>,
    next_seq: u64,

    program_exit: Option<ProgramExit>,

    view_dirty: bool,
}

fn waiting(node: &mut TaskNode, exec: &mut dyn TaskExecutor, now_ms: u32) -> bool {
    if node.text_rest {
        if exec.text_auto_mode() && !exec.text_reveal_complete() {
            return true;
        }
        node.text_rest = false;
        exec.consume_text_clear_request();
    }
    if exec.dialog_pending(&node.id) {
        return true;
    }
    node.wait_frames = node.wait_frames.saturating_sub(1);
    if let Some(deadline) = node.deadline_ms {
        if now_ms < deadline {
            return true;
        }
        node.deadline_ms = None;
    }
    node.wait_frames > 0
}

pub fn task_ids(nodes: &[TaskNode]) -> BTreeMap<&str, (u32, u32)> {
    nodes
        .iter()
        .map(|n| (n.id.as_str(), (n.script_id, n.pc)))
        .collect()
}

pub fn nesting_error(what: &str, depth: usize, limit: usize) -> yu_diag::Diag {
    diag::fatal(
        code::rt::NESTING,
        Boundary::Script,
        format!("{what} nesting over the cap: now {depth}, engine cap {limit}"),
    )
}
