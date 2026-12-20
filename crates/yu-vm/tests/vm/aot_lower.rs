#![cfg(yu_aot)]

use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_vm::vm::plan::ExprRef;
use yu_vm::vm::plan::Op;
use yu_vm::vm::plan::aot::Sink;
use yu_vm::vm::plan::aot::lower;
use yu_vm::vm::plan::apply::Plan;

use super::scalar;

#[test]
fn sequential_noop_else_always_and_loop_inf_lower_inline() {
    let op = |opcode, plan| Op { opcode, plan };
    assert_eq!(lower(op(10, Plan::Noop), &[]).unwrap().sink, Sink::Noop);
    assert_eq!(lower(op(11, Plan::ElseAlways), &[]).unwrap().sink, Sink::ElseAlways);
    let loop_inf = lower(op(12, Plan::LoopInf { end_pc: 40 }), &[]).unwrap();
    assert_eq!(loop_inf.sink, Sink::Loop(40));
    assert_eq!(loop_inf.regs, [yu_vm::vm::plan::aot::Reg::Imm(-1)]);

    let body = [op(10, Plan::Noop), op(11, Plan::ElseAlways), scalar(ExprRef::Const(7))];
    let mut stmts = Vec::new();
    for o in body {
        stmts.push(lower(o, &[]).unwrap());
    }
    stmts[2].sink = Sink::Assign(200, 0);
    let mut code = String::new();
    yu_vm::vm::plan::aot::emit(&mut code, 3, 5, &stmts);
    assert!(code.contains("st.pc=6;"));
    assert!(code.contains("st.pc=7;"));
    assert!(code.contains("st.if_stack.last()?;"));
}

#[test]
fn scalar_string_and_float_assignments_lower_for_matching_spaces_only() {
    let dollar = VarRef::new(VarSpace::Dollar, 42);
    let at = VarRef::new(VarSpace::At, 42);
    let op = |plan| Op { opcode: 20, plan };
    for plan in [
        Plan::LetStrLit { var: dollar, span: 3 },
        Plan::DeclareStrLit { var: dollar, span: 3 },
        Plan::LetStrVar {
            dst: dollar,
            src: dollar,
        },
        Plan::DeclareStrVar {
            dst: dollar,
            src: dollar,
        },
        Plan::DeclareFloat { var: at, pool_idx: 1 },
    ] {
        assert!(lower(op(plan), &[]).is_some());
    }
    for plan in [
        Plan::LetStrLit { var: at, span: 3 },
        Plan::DeclareStrLit { var: at, span: 3 },
        Plan::LetStrVar { dst: at, src: dollar },
        Plan::DeclareStrVar { dst: dollar, src: at },
        Plan::DeclareFloat {
            var: dollar,
            pool_idx: 1,
        },
    ] {
        assert!(lower(op(plan), &[]).is_none());
    }
}
