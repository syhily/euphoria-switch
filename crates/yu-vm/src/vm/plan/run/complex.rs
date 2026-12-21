use crate::Vm;
use crate::VmError;
use crate::task::StepOutcome;
use crate::vm::ExecState;
use crate::vm::plan::Op;
use crate::vm::plan::Plan;

impl Vm {
    #[inline]
    pub(crate) fn run_complex_op(
        &mut self,
        st: &mut ExecState,
        script_id: u32,
        pc: u32,
        op: Op,
    ) -> Result<Option<StepOutcome>, VmError> {
        match op.plan {
            #[cfg(yu_aot)]
            Plan::Native(_) => self.run_loop_plan(st, script_id, pc, op.plan),
            Plan::NumberedLayers(_) => self.run_loop_plan(st, script_id, pc, op.plan),
            Plan::TransferRow { .. } => self.run_loop_plan(st, script_id, pc, op.plan),
            Plan::RowCopy(_) => self.run_loop_plan(st, script_id, pc, op.plan),
            Plan::LoopFill(_) => self.run_loop_plan(st, script_id, pc, op.plan),
            Plan::Shift { .. } => self.run_loop_plan(st, script_id, pc, op.plan),
            Plan::LetArray { .. } => self.run_assign_plan(st, script_id, op.plan),
            Plan::LetStrLit { .. } => self.run_assign_plan(st, script_id, op.plan),
            Plan::LetStrVar { .. } => self.run_assign_plan(st, script_id, op.plan),
            Plan::LetStrParts { .. } => self.run_assign_plan(st, script_id, op.plan),
            Plan::LetStrArray { .. } => self.run_assign_plan(st, script_id, op.plan),
            Plan::DeclareFloat { .. } => self.run_assign_plan(st, script_id, op.plan),
            Plan::DeclareStrLit { .. } => self.run_assign_plan(st, script_id, op.plan),
            Plan::DeclareStrVar { .. } => self.run_assign_plan(st, script_id, op.plan),
            Plan::DeclareStrParts { .. } => self.run_assign_plan(st, script_id, op.plan),
            Plan::VarInfo(_) => self.run_assign_plan(st, script_id, op.plan),
            Plan::Cg { .. } => self.run_flow_call_plan(st, script_id, pc, op.plan),
            Plan::CgAct(_) => self.run_flow_call_plan(st, script_id, pc, op.plan),
            Plan::Go(_) => self.run_flow_call_plan(st, script_id, pc, op.plan),
            Plan::Gosub(_) => self.run_flow_call_plan(st, script_id, pc, op.plan),
            Plan::Return { .. } => self.run_flow_call_plan(st, script_id, pc, op.plan),
            _ => unreachable!("handled by run_op"),
        }
    }
}
