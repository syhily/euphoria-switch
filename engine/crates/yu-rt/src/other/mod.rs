mod gosub;
mod handlers;
mod scenario;
mod startup;
mod sysvar;

use crate::task::StepOutcome;
use crate::value::{Value, VarRef};
use crate::vm::{Cmd, ExecState, Vm, VmError};
use yu_log::Diag;

pub(crate) struct State {
    pub(crate) drop_files: Vec<Vec<u8>>,
   
   
   
   
    pub(crate) drop_file_num: i32,
    pub(crate) last_text_lines: usize,
    pub(crate) gosub_frames: std::collections::BTreeMap<String, Vec<gosub::GosubFrame>>,
   
    pub(crate) statics_applied: std::collections::BTreeSet<u32>,
   
    pub(crate) scenario_lex: scenario::LexState,
   
   
   
   
    pub(crate) read_diags: std::cell::RefCell<Vec<Diag>>,
}

impl State {
    fn new() -> Self {
        Self {
            drop_files: Vec::new(),
            drop_file_num: 0,
            last_text_lines: 0,
            gosub_frames: std::collections::BTreeMap::new(),
            statics_applied: std::collections::BTreeSet::new(),
            scenario_lex: scenario::LexState::default(),
            read_diags: std::cell::RefCell::new(Vec::new()),
        }
    }
}

pub(crate) fn install(vm: &mut Vm) {
    vm.other = Some(State::new());
}

pub(crate) fn apply_initial_script_statics(vm: &mut Vm) {
    if let Some(script_id) = vm.main_script_id() {
        if let Some(Err(d)) = vm.other_on_script_loaded(script_id) {
            vm.report(d);
        }
    }
}

impl Vm {
   
    pub(crate) fn other_intercept_command(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Option<Result<StepOutcome, VmError>> {
        if self.other.is_none() {
            return None;
        }
        handlers::dispatch(self, st, cmd)
    }

   
    pub(crate) fn other_sysvar_get(
        &self,
        st: &ExecState,
        var: VarRef,
        indices: &[i64],
    ) -> Option<Result<Value, Diag>> {
        let state = self.other.as_ref()?;
        sysvar::read(self, state, st, var, indices)
    }

   
    pub(crate) fn other_on_script_loaded(&mut self, script_id: u32) -> Option<Result<(), Diag>> {
        let applied = {
            let state = self.other.as_ref()?;
            state.statics_applied.contains(&script_id)
        };
        if applied {
            return Some(Ok(()));
        }
        let result = startup::apply_script_statics(self, script_id);
        if let Some(state) = self.other.as_mut() {
            state.statics_applied.insert(script_id);
        }
        Some(result)
    }

   
    pub(crate) fn other_text_reveal_complete(&self) -> Option<bool> {
        if self.other.is_none() {
            return None;
        }
        Some(self.text_window_none() || self.text_line_complete_now())
    }

   
    pub(crate) fn drain_other_read_diags(&mut self) {
        let Some(state) = self.other.as_ref() else {
            return;
        };
       
        if state.read_diags.borrow().is_empty() {
            return;
        }
        let queued: Vec<Diag> = state.read_diags.borrow_mut().drain(..).collect();
        for d in queued {
            self.report(d);
        }
    }
}
