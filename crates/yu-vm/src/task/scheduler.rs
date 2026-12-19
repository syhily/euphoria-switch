use std::time::Instant;

use crate::task::ChainReport;
use crate::task::PumpCtx;
use crate::task::PumpProfile;
use crate::task::TaskExecutor;
use crate::task::TaskNode;
use crate::task::TaskSeed;
use crate::task::insert_sorted;
use crate::task::pump::pump_node;
use crate::task::sort_nodes;
use crate::task::waiting;

pub struct Scheduler {
    pub(super) nodes: Vec<TaskNode>,
    pub(super) frame: u64,
    pub(super) next_seq: u64,

    pub(super) extra_frame: bool,

    pub(super) pump_cap: Option<usize>,
    pub(super) pump_profile: bool,
}

impl Default for Scheduler {
    fn default() -> Self {
        Self::new()
    }
}

impl Scheduler {
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            frame: 0,
            next_seq: 0,
            extra_frame: false,
            pump_cap: None,
            pump_profile: false,
        }
    }

    pub fn set_pump_profile(&mut self, enabled: bool) {
        self.pump_profile = enabled;
    }

    #[must_use]
    pub fn live_tasks(&self) -> usize {
        self.nodes
            .iter()
            .filter(|n| !n.finished && n.active && n.enabled)
            .count()
    }

    pub fn with_pump_cap(mut self, cap: Option<usize>) -> Self {
        self.pump_cap = cap;
        self
    }

    pub fn set_pump_cap(&mut self, cap: Option<usize>) {
        self.pump_cap = cap;
    }

    pub fn spawn(&mut self, seed: TaskSeed) -> usize {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        insert_sorted(&mut self.nodes, TaskNode::from_seed(seed, seq))
    }

    pub fn upsert(&mut self, seed: TaskSeed) -> usize {
        if let Some(i) = self.nodes.iter().position(|n| n.id == seed.id) {
            let mut node = self.nodes.remove(i);
            node.reconfigure(seed);
            insert_sorted(&mut self.nodes, node)
        } else {
            self.spawn(seed)
        }
    }

    pub fn finish_by_id(&mut self, id: &str) -> bool {
        match self.nodes.iter().position(|n| n.id == id) {
            Some(i) => {
                self.nodes.remove(i);
                true
            }
            None => false,
        }
    }

    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> bool {
        match self.nodes.iter_mut().find(|n| n.id == id) {
            Some(n) => {
                n.enabled = enabled;
                true
            }
            None => false,
        }
    }

    pub fn nodes(&self) -> &[TaskNode] {
        &self.nodes
    }

    pub fn node(&self, i: usize) -> Option<&TaskNode> {
        self.nodes.get(i)
    }

    pub fn node_mut(&mut self, id: &str) -> Option<&mut TaskNode> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    pub fn find_by_id(&self, id: &str) -> Option<&TaskNode> {
        self.nodes.iter().find(|n| n.id == id && !n.finished)
    }

    pub fn main_node(&self) -> Option<&TaskNode> {
        self.nodes.iter().find(|n| n.main && !n.finished)
    }

    pub fn frame(&self) -> u64 {
        self.frame
    }

    pub fn text_waiting(&self) -> bool {
        self.nodes.iter().any(|n| n.text_rest)
    }

    pub fn tick_frame(&mut self, exec: &mut dyn TaskExecutor, now_ms: u32) -> ChainReport {
        let mut report = ChainReport {
            profile: self.pump_profile.then(PumpProfile::default),
            ..Default::default()
        };

        self.frame = self.frame.wrapping_add(1);
        exec.begin_logical_frame(self.frame);
        loop {
            self.extra_frame = false;
            self.step_frame(exec, now_ms, &mut report);
            report.logical_frames += 1;

            if report.program_exit.is_some() || !self.extra_frame {
                break;
            }
        }
        exec.end_logical_frame(self.frame);

        if let Some(m) = self.nodes.iter().find(|n| n.main) {
            report.main_finished |= m.finished;
        }
        if report.program_exit.is_some() {
            report.main_finished = true;
            for n in &mut self.nodes {
                n.finished = true;
            }
        }
        self.nodes.retain(|n| !n.finished);
        report
    }

    pub(super) fn step_frame(&mut self, exec: &mut dyn TaskExecutor, now_ms: u32, report: &mut ChainReport) {
        let stamp = self.frame;
        let mut nodes = std::mem::take(&mut self.nodes);

        let end = nodes.len();
        let mut ctx = PumpCtx {
            cap: self.pump_cap,
            extra: false,
            pending: Vec::new(),
            next_seq: self.next_seq,
            program_exit: None,
            view_dirty: true,
        };
        let mut visited = 0usize;
        while visited < end {
            let Some(i) = nodes.iter().position(|n| n.last_frame != stamp) else {
                break;
            };
            nodes[i].last_frame = stamp;
            visited += 1;
            if !nodes[i].enabled || !nodes[i].active || nodes[i].finished {
                continue;
            }

            let start = report.profile.as_ref().map(|_| Instant::now());
            let blocked = waiting(&mut nodes[i], exec, now_ms);
            if let (Some(p), Some(start)) = (&mut report.profile, start) {
                p.wait_check += start.elapsed();
                p.wait_checks += 1;
                p.blocked += u64::from(blocked);
            }
            if blocked {
                continue;
            }
            let seq = nodes[i].seq;
            pump_node(exec, &mut nodes, seq, &mut ctx, report);
            report.tasks_stepped += 1;
            if ctx.program_exit.is_some() {
                break;
            }
        }
        self.next_seq = ctx.next_seq;
        let extra = ctx.extra;
        let mut pending = std::mem::take(&mut ctx.pending);
        if ctx.program_exit.is_some() {
            for n in pending.iter_mut() {
                n.finished = true;
            }
            pending.clear();
        }
        nodes.append(&mut pending);
        sort_nodes(&mut nodes);
        self.nodes = nodes;
        self.extra_frame |= extra;
        report.program_exit = ctx.program_exit;
    }
}
