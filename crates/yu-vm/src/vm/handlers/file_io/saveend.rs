use yu_model::event::Domain;
use yu_model::value::ElemType;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;

impl Vm {
    pub(crate) fn op_saveend(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let args = self.eval_arg_windows(st, cmd);
        self.emit_domain(Domain::Save, "SAVEEND", args);
        if let Some(host) = self.save_host.as_mut() {
            host.save_end();
        }
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn compose_layer_id(id: &[u8], idno: Option<i64>) -> Vec<u8> {
        match idno {
            Some(n) => {
                let mut out = Vec::with_capacity(id.len() + 1 + 20);
                out.extend_from_slice(id);
                out.push(b'.');
                out.extend_from_slice(n.to_string().as_bytes());
                out
            }
            None => id.to_vec(),
        }
    }

    pub(crate) fn group_of_name(name: &str) -> (ElemType, u8) {
        let (ty, rest) = if let Some(rest) = name.strip_prefix("G_INT") {
            (ElemType::Int, rest)
        } else if let Some(rest) = name.strip_prefix("G_FLT") {
            (ElemType::Float, rest)
        } else {
            (ElemType::Str, name.strip_prefix("G_STR").unwrap_or(""))
        };
        (ty, rest.parse::<u8>().unwrap_or(1))
    }

    pub(crate) fn ensure_sd_ext(name: &str) -> String {
        if name.ends_with(".sd") {
            name.to_string()
        } else {
            format!("{name}.sd")
        }
    }
}
