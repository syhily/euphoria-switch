#[cfg(yu_aot)]
use yu_model::value::VarRef;
#[cfg(yu_aot)]
use yu_model::value::VarSpace;
#[cfg(yu_aot)]
use yu_vm::vm::plan::ExprRef;
#[cfg(yu_aot)]
use yu_vm::vm::plan::Op;
#[cfg(yu_aot)]
use yu_vm::vm::plan::apply::Plan;

#[cfg(yu_aot)]
pub(crate) fn scalar(expr: ExprRef) -> Op {
    Op {
        opcode: 7,
        plan: Plan::LetScalar {
            var: VarRef::new(VarSpace::At, 1400),
            op: 0,
            value: expr,
        },
    }
}
