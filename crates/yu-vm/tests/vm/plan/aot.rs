#![cfg(yu_aot)]
use yu_vm::value::VarRef;
use yu_vm::value::VarSpace;
use yu_vm::vm::ExecState;
use yu_vm::vm::LabelTarget;
use yu_vm::vm::plan::aot::*;
use yu_vm::vm::plan::apply::Plan;
use yu_vm::vm::plan::expr::ExprOp;
use yu_vm::vm::plan::script::ScriptBuilder;
use yu_vm::vm::plan::script::enter_loop;
use yu_vm::vm::plan::*;

fn scalar(expr: ExprRef) -> Op {
    Op {
        opcode: 7,
        plan: Plan::LetScalar {
            var: VarRef::new(VarSpace::At, 1400),
            op: 0,
            value: expr,
        },
    }
}
