use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::value::ElemType;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::CmdWindow;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;
use crate::vm::handlers::windows::windows_error;

impl Vm {
    pub(crate) fn op_declare(&mut self, st: &ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        if cmd.windows.is_empty() {
            return Err(windows_error(cmd, "the declare command is missing its variable window").into());
        }
        let ty = match cmd.name.as_str() {
            "INT" => ElemType::Int,
            "FLT" => ElemType::Float,
            "STR" => ElemType::Str,
            _ => unreachable!(),
        };

        if let Some(plan) = &cmd.windows[0].lvalue_plan {
            let init = match cmd.windows.get(1) {
                None => Some(ty.default_value()),
                Some(w) if w.payload.is_empty() => Some(ty.default_value()),
                Some(w) => w.const_value.clone(),
            };
            if plan.indices.is_empty()
                && let Some(init) = init
            {
                self.store.reset_declared(plan.var, ty, &[], &init);
                return Ok(StepOutcome::Continue);
            }
            if let Some(indices) = self.lvalue_indices_fast(plan) {
                let init = match init {
                    Some(init) => init,
                    None => self.eval_window(st, &cmd.windows[1])?,
                };
                let dims: smallvec::SmallVec<[usize; 8]> = indices.iter().map(|&d| d.max(0) as usize).collect();
                self.store.reset_declared(plan.var, ty, &dims, &init);
                return Ok(StepOutcome::Continue);
            }
        }
        let target = self.decl_target(st, &cmd.windows[0])?;
        let dims: smallvec::SmallVec<[usize; 8]> = target.iter().map(|&d| d.max(0) as usize).collect();
        let init = match cmd.windows.get(1) {
            Some(w) if !w.payload.is_empty() => self.eval_window(st, w)?,
            _ => ty.default_value(),
        };

        let decl_target = target_var(&cmd.windows[0])?;
        self.store.reset_declared(decl_target, ty, &dims, &init);
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn decl_target(
        &mut self,
        st: &ExecState,
        w: &CmdWindow,
    ) -> Result<smallvec::SmallVec<[i64; 4]>, VmError> {
        let lv = self.eval_lvalue_window(st, w)?;
        Ok(lv.indices)
    }

    pub(crate) fn write_target(
        &mut self,
        _st: &ExecState,
        target: &yu_model::expr::LValue,
        v: &Value,
    ) -> Result<(), VmError> {
        let var = self.canonical_var(target.var);
        if var.id < self.env.sys_count {
            return Err(diag::unimplemented(
                code::rt::SYSVAR_WRITE,
                Boundary::Script,
                format!(
                    "write to system variable {} (semantics not evidenced; DIV-RT-007)",
                    var.display()
                ),
            )
            .into());
        }
        self.store.write(var, &target.indices, v)?;
        Ok(())
    }

    pub(crate) fn write_target_owned(
        &mut self,
        _st: &ExecState,
        target: &yu_model::expr::LValue,
        v: Value,
    ) -> Result<(), VmError> {
        let var = self.canonical_var(target.var);
        if var.id < self.env.sys_count {
            return Err(diag::unimplemented(
                code::rt::SYSVAR_WRITE,
                Boundary::Script,
                format!(
                    "write to system variable {} (semantics not evidenced; DIV-RT-007)",
                    var.display()
                ),
            )
            .into());
        }
        self.store.write_owned(var, &target.indices, v)?;
        Ok(())
    }
}

pub(crate) fn target_var(w: &CmdWindow) -> Result<VarRef, yu_diag::Diag> {
    let decoded;
    let instrs: &[yu_model::expr::RawInstr] = match &w.instrs {
        Some(instrs) => instrs,
        None => {
            decoded = yu_model::expr::decode(&w.payload)?;
            &decoded
        }
    };
    let first = instrs
        .iter()
        .find(|i| matches!(i.op, 0x48 | 0x56 | 0x76))
        .ok_or_else(|| {
            diag::fatal(
                code::rt::EXPR_MALFORMED,
                Boundary::Script,
                "the declare window has no variable reference",
            )
        })?;
    if first.payload.len() != 3 {
        return Err(diag::fatal(
            code::rt::EXPR_MALFORMED,
            Boundary::Script,
            "the variable reference payload is not 3 bytes",
        ));
    }
    Ok(VarRef::new(
        VarSpace::from_prefix(first.payload[0]),
        u16::from_le_bytes([first.payload[1], first.payload[2]]),
    ))
}
