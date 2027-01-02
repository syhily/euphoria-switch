use crate::vm::ExecState;

pub struct ExecFrames {
    pub(crate) exec: rustc_hash::FxHashMap<String, Box<ExecState>>,

    pub(crate) exec_slot: Option<(String, Box<ExecState>)>,

    pub(crate) exec_slot_seq: u64,
}

impl ExecFrames {
    pub(crate) fn exec_of(&self, id: &str) -> Option<&ExecState> {
        if let Some((slot_id, st)) = &self.exec_slot
            && slot_id == id
        {
            return Some(st);
        }
        self.exec.get(id).map(|st| &**st)
    }
    pub(crate) fn flush_exec_slot(&mut self) {
        if let Some((id, st)) = self.exec_slot.take() {
            self.exec.insert(id, st);
        }
        self.exec_slot_seq = u64::MAX;
    }
    #[must_use]
    pub fn task_positions(&self) -> Vec<(String, u32, u32)> {
        let mut out: Vec<(String, u32, u32)> = self
            .exec
            .iter()
            .map(|(name, state)| (name.clone(), state.script_id, state.pc))
            .collect();
        if let Some((name, state)) = &self.exec_slot {
            out.push((name.clone(), state.script_id, state.pc));
        }
        out.sort();
        out
    }
}
