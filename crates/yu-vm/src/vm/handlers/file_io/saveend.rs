use yu_model::event::Domain;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;

impl Vm {
    pub(crate) fn op_saveend(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let args = self.eval_arg_windows(st, cmd);
        self.emit_domain(Domain::Save, "SAVEEND", args);
        if let Some(host) = self.hosts.save_host.as_mut() {
            host.save_end();
        }
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn ensure_sd_ext(name: &str) -> String {
        if name.ends_with(".sd") {
            name.to_string()
        } else {
            format!("{name}.sd")
        }
    }
}
