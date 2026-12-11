pub(crate) mod product;
pub(crate) mod text;

use crate::code;
use crate::diag;
use crate::event::{ArgValue, Domain};
use crate::expr::LValue;
use crate::semantics::{TextInfoMode, TextMode};
use crate::task::StepOutcome;
use crate::value::{ElemType, Value, VarRef, VarSpace};
use crate::vm::{Cmd, ExecState, Vm, VmError};
use yu_log::Boundary;

pub(crate) fn dispatch(
    vm: &mut Vm,
    st: &mut ExecState,
    cmd: &Cmd,
) -> Option<Result<StepOutcome, VmError>> {
    match cmd.name.as_str() {
        "GOSUB" => Some(vm.other_op_gosub(st, cmd)),
        "RETURN" => Some(vm.other_op_return(st, cmd)),
        "PRODUCT" => Some(vm.op_product(st, cmd)),
       
       
        "TEXT" if vm.semantics().text == TextMode::FileArray => {
            Some(vm.other_op_text_file(st, cmd))
        }
       
       
        "TEXTINFO" if vm.semantics().textinfo == TextInfoMode::Inert => {
            Some(Ok(StepOutcome::Continue))
        }
        _ => None,
    }
}
