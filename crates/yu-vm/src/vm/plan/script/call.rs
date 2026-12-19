use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::tables::ScriptFile;
use yu_model::tables::WindowRec;
use yu_model::value::VarSpace;

use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;
use crate::vm::plan::CallArg;
use crate::vm::plan::CallArgExpr;
use crate::vm::plan::CallPlan;
use crate::vm::plan::ParamTy;
use crate::vm::plan::Plan;
use crate::vm::plan::script::ScriptBuilder;

impl Vm {
    pub(crate) fn compile_call_arg(
        &self,
        opcode: u8,
        w: &WindowRec,
        script: &ScriptFile,
        builder: &mut ScriptBuilder,
    ) -> Option<CallArg> {
        let (n, ty) = self.param_plan(opcode, w.kind);
        if !(1..=16).contains(&n) {
            return None;
        }
        let idx = (n - 1) as u8;
        let instrs = self.decode_window_strict(script.window_payload(w))?;
        let expr = match ty {
            ParamTy::Int | ParamTy::Raw => CallArgExpr::Int(self.compile_expr_instrs(&instrs, builder)?),
            ParamTy::Str => {
                if let Some(bytes) = self.decode_str_literal(&instrs) {
                    CallArgExpr::StrLit(builder.add_str(&bytes)?)
                } else if let Some(var) = yu_model::expr::single_value_var(&instrs) {
                    if var.space == VarSpace::Dollar && var.id >= self.sys_count {
                        CallArgExpr::StrVar(var)
                    } else {
                        return None;
                    }
                } else {
                    let (start, len) = self.compile_str_expr_checked(&instrs, builder)?;
                    CallArgExpr::StrParts { start, len }
                }
            }
            ParamTy::Float => return None,
        };
        Some(CallArg { idx, ty, expr })
    }

    pub(crate) fn compile_gosub(
        &self,
        opcode: u8,
        windows: &[WindowRec],
        script: &ScriptFile,
        builder: &mut ScriptBuilder,
    ) -> Option<Plan> {
        let w0 = self.decode_window_strict(script.window_payload(&windows[0]))?;
        let name = self.decode_str_literal(&w0)?;
        if name.is_empty() {
            return None;
        }
        let target = self.find_label_target(&name)?;
        let mark = builder.checkpoint();
        let args_start = builder.call_args.len();
        for w in &windows[1..] {
            if w.length == 0 {
                continue;
            }
            match self.compile_call_arg(opcode, w, script, builder) {
                Some(arg) => builder.call_args.push(arg),
                None => {
                    builder.call_args.truncate(args_start);
                    builder.rollback(mark);
                    return None;
                }
            }
        }
        let args_len = builder.call_args.len() - args_start;
        if args_len > 16 {
            builder.call_args.truncate(args_start);
            builder.rollback(mark);
            return None;
        }
        let call_idx = u32::try_from(builder.calls.len()).ok()?;
        let args_start_u32 = u32::try_from(args_start).ok()?;
        builder.calls.push(CallPlan {
            target,
            args_start: args_start_u32,
            args_len: args_len as u8,
        });
        Some(Plan::Gosub(call_idx))
    }

    pub(crate) fn compile_return(
        &self,
        opcode: u8,
        windows: &[WindowRec],
        script: &ScriptFile,
        builder: &mut ScriptBuilder,
    ) -> Option<Plan> {
        let mark = builder.checkpoint();
        let rets_start = builder.call_args.len();
        for w in windows {
            if w.length == 0 {
                continue;
            }
            match self.compile_call_arg(opcode, w, script, builder) {
                Some(arg) => builder.call_args.push(arg),
                None => {
                    builder.call_args.truncate(rets_start);
                    builder.rollback(mark);
                    return None;
                }
            }
        }
        let rets_len = builder.call_args.len() - rets_start;
        if rets_len > 16 {
            builder.call_args.truncate(rets_start);
            builder.rollback(mark);
            return None;
        }
        let rets_start_u32 = u32::try_from(rets_start).ok()?;
        Some(Plan::Return {
            rets_start: rets_start_u32,
            rets_len: rets_len as u8,
        })
    }

    pub(crate) fn compile_shift(&self, opcode: u8, windows: &[WindowRec], script: &ScriptFile) -> Option<Plan> {
        let [set, action] = windows else { return None };
        if set.kind != 0 || action.kind < 2 || set.length == 0 || action.length == 0 {
            return None;
        }
        let params = &self.tables.boot.yscm.command(opcode)?.params;
        let push = match params.get(usize::from(action.kind))?.name.as_str() {
            "PUSH" => true,
            "POP" => false,
            _ => return None,
        };
        let var = yu_model::expr::single_var(&self.decode_window_strict(script.window_payload(set))?)?;
        let pos = yu_model::expr::single_value_var(&self.decode_window_strict(script.window_payload(action))?)?;
        if !self.plain_var(var) || !self.plain_var(pos) || pos.space != VarSpace::At {
            return None;
        }
        Some(Plan::Shift { var, pos: pos.id, push })
    }

    #[inline]
    pub(crate) fn fast_jump(
        &mut self,
        st: &mut ExecState,
        to_script: u32,
        to_pc: u32,
        base_a: u8,
    ) -> Result<(), VmError> {
        let index = to_script as usize;
        let count = match self.compiled.get(index).and_then(Option::as_ref) {
            Some(table) => {
                let count = table.ops.len();
                if let Some(result) = self.extension_on_script_loaded(to_script) {
                    result?;
                }
                count
            }
            None => {
                self.ensure_script(to_script)?;
                self.compiled[index].as_ref().expect("script compiled above").ops.len()
            }
        };
        if to_pc as usize >= count {
            return Err(diag::fatal(
                code::rt::LABEL,
                Boundary::Script,
                format!("jump target s{to_script} pc={to_pc} exceeds the script's {count} groups"),
            )
            .into());
        }
        st.script_id = to_script;
        st.pc = to_pc;
        st.base_a = base_a;
        Ok(())
    }
}
