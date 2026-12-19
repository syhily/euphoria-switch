pub(crate) mod product;
mod scenario_tokens;
pub mod text;

use yu_diag::Boundary;

use crate::code;
use crate::diag;
use crate::event::ArgValue;
use crate::event::Domain;
use crate::expr::LValue;
use crate::semantics::TextInfoMode;
use crate::semantics::TextMode;
use crate::task::StepOutcome;
use crate::value::ElemType;
use crate::value::Value;
use crate::value::VarRef;
use crate::value::VarSpace;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;

pub(crate) fn dispatch(vm: &mut Vm, st: &mut ExecState, cmd: &Cmd) -> Option<Result<StepOutcome, VmError>> {
    match cmd.name.as_str() {
        "GOSUB" => Some(vm.extension_op_gosub(st, cmd)),
        "RETURN" => Some(vm.extension_op_return(st, cmd)),
        "PRODUCT" => Some(vm.op_product(st, cmd)),

        "TEXT" if vm.semantics().text == TextMode::FileArray => Some(vm.extension_op_text_file(st, cmd)),

        "TEXTINFO" if vm.semantics().textinfo == TextInfoMode::Inert => Some(Ok(StepOutcome::Continue)),
        _ => None,
    }
}
