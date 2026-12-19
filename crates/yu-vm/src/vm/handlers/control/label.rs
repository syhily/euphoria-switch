use yu_diag::Boundary;

use crate::Value;
use crate::code;
use crate::diag;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;
use crate::vm::handlers::helpers::cp932_lossy;
use crate::vm::handlers::helpers::windows_error;
impl Vm {
    pub(crate) fn label_from_window(
        &mut self,
        st: &ExecState,
        cmd: &Cmd,
        index: usize,
    ) -> Result<crate::vm::LabelTarget, VmError> {
        match self.label_from_window_opt(st, cmd, index, false)? {
            Some(target) => Ok(target),
            None => Err(diag::fatal(
                code::rt::LABEL,
                Boundary::Script,
                "label does not exist: (empty label)".to_string(),
            )
            .into()),
        }
    }

    pub(crate) fn label_from_window_opt(
        &mut self,
        st: &ExecState,
        cmd: &Cmd,
        index: usize,
        empty_ok: bool,
    ) -> Result<Option<crate::vm::LabelTarget>, VmError> {
        let w = cmd
            .windows
            .get(index)
            .ok_or_else(|| windows_error(cmd, "missing the label window"))?;

        if let Some(target) = w.label {
            return Ok(Some(target));
        }
        let constant = w.label_const;
        let site = (st.script_id, cmd.pc);
        if constant {
            if let Some(hit) = self.label_cache.get(&site) {
                return Ok(Some(*hit));
            }
        }
        let value = self.eval_window(st, w)?;
        let Value::Str(name) = value else {
            return Err(diag::fatal(
                code::rt::VAR_TYPE,
                Boundary::Script,
                format!("label arguments must be strings; got {}", value.type_name()),
            )
            .into());
        };
        if name.is_empty() {
            return if empty_ok {
                Ok(None)
            } else {
                Err(diag::fatal(
                    code::rt::LABEL,
                    Boundary::Script,
                    "label does not exist: (empty label)".to_string(),
                )
                .into())
            };
        }
        let label = self.find_label_target(&name).ok_or_else(|| {
            let d = diag::fatal(
                code::rt::LABEL,
                Boundary::Script,
                format!("label does not exist: {}", cp932_lossy(&name)),
            );
            VmError::Fatal(d)
        })?;
        let target = label;
        if constant {
            self.label_cache.insert(site, target);
        }
        Ok(Some(target))
    }
}
