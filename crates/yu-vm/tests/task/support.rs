use std::collections::HashMap;
use std::collections::VecDeque;

use yu_vm::task::Effect;
use yu_vm::task::StepOutcome;
use yu_vm::task::TaskExecutor;
use yu_vm::task::TaskNode;
use yu_vm::task::TaskSeed;
use yu_vm::task::TaskView;

pub(crate) fn strings(value: &str) -> Vec<String> {
    value
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim().trim_matches('"').to_string())
        .collect()
}

pub(crate) struct MockExec {
    pub(crate) scripts: HashMap<String, VecDeque<StepOutcome>>,
    pub(crate) effects_on_first: HashMap<String, Vec<Effect>>,
    pub(crate) first_seen: HashMap<String, usize>,
    pub(crate) calls: Vec<String>,
    pub(crate) view: Vec<TaskView>,
    pub(crate) unfinished_at_call: Vec<(String, Vec<String>)>,
    pub(crate) fail_once: HashMap<String, String>,
}

impl MockExec {
    pub(crate) fn new() -> Self {
        Self {
            scripts: HashMap::new(),
            effects_on_first: HashMap::new(),
            first_seen: HashMap::new(),
            calls: Vec::new(),
            view: Vec::new(),
            unfinished_at_call: Vec::new(),
            fail_once: HashMap::new(),
        }
    }
    pub(crate) fn script(mut self, id: &str, outs: Vec<StepOutcome>) -> Self {
        self.scripts.insert(id.to_string(), outs.into());
        self
    }
    pub(crate) fn effects(mut self, id: &str, e: Vec<Effect>) -> Self {
        self.effects_on_first.insert(id.to_string(), e);
        self
    }
    pub(crate) fn fail_once(mut self, id: &str, msg: &str) -> Self {
        self.fail_once.insert(id.to_string(), msg.to_string());
        self
    }
    pub(crate) fn count(&self, id: &str) -> usize {
        self.calls.iter().filter(|c| c.as_str() == id).count()
    }
}

impl TaskExecutor for MockExec {
    fn step_command(&mut self, task: &mut TaskNode) -> Result<StepOutcome, String> {
        self.calls.push(task.id.clone());
        let unfinished = self.view.iter().filter(|v| !v.finished).map(|v| v.id.clone()).collect();
        self.unfinished_at_call.push((task.id.clone(), unfinished));
        task.pc += 1;
        if let Some(msg) = self.fail_once.remove(&task.id) {
            return Err(msg);
        }
        Ok(self
            .scripts
            .get_mut(&task.id)
            .and_then(|q| q.pop_front())
            .unwrap_or(StepOutcome::Yield))
    }
    fn sync_task_view(&mut self, view: Vec<TaskView>) {
        self.view = view;
    }
    fn drain_effects(&mut self) -> Vec<Effect> {
        let Some(id) = self.calls.last().cloned() else {
            return Vec::new();
        };
        let n = self.first_seen.entry(id.clone()).or_insert(0);
        *n += 1;
        if *n == 1 {
            self.effects_on_first.remove(&id).unwrap_or_default()
        } else {
            Vec::new()
        }
    }
    fn task_removed(&mut self, _id: &str) {}
}

pub(crate) fn seed(id: &str) -> TaskSeed {
    TaskSeed {
        id: id.to_string(),
        script_id: 0,
        pc: 0,
        enabled: true,
        active: true,
        priority: 1,
        main: false,
    }
}

pub(crate) fn seed_z(id: &str, priority: i64) -> TaskSeed {
    TaskSeed { priority, ..seed(id) }
}
