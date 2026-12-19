use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::value::Value;

use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;

pub(crate) type NamedCommandArgs<'a> = smallvec::SmallVec<[(u8, &'a str, yu_model::value::Value); 8]>;

impl Vm {
    pub(crate) fn named_command_values<'a>(
        &mut self,
        st: &ExecState,
        cmd: &'a Cmd,
    ) -> Result<NamedCommandArgs<'a>, VmError> {
        let names: &[String] = &cmd.param_names;
        let mut out = smallvec::SmallVec::new();
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let name = names.get(usize::from(w.rec.kind)).map(String::as_str).unwrap_or("");

            let value = self.eval_window(st, w)?;
            out.push((w.rec.kind, name, value));
        }
        Ok(out)
    }

    pub(crate) fn emit_domain_from_values(
        &mut self,
        name: &str,
        domain: Domain,
        vals: smallvec::SmallVec<[(u8, &str, Value); 8]>,
    ) {
        let args = vals
            .into_iter()
            .map(|(slot, _, value)| ArgValue::new(slot, value))
            .collect();
        self.emit_domain(domain, name.to_string(), args);
    }
}
