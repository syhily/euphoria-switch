#![cfg(yu_aot)]

use std::collections::BTreeSet;

use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_vm::vm::plan::ExprOp;
use yu_vm::vm::plan::ExprRef;
use yu_vm::vm::plan::Op;
use yu_vm::vm::plan::aot::Sink;
use yu_vm::vm::plan::aot::lower;
use yu_vm::vm::plan::apply::Plan;

use crate::support::scalar;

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
    yu_vm::vm::plan::aot::emit(&mut code, 3, 5, &stmts, &BTreeSet::new());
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

#[test]
fn extra_expression_operands_lower_into_native_registers() {
    let at = |id| VarRef::new(VarSpace::At, id);
    let cases: Vec<Vec<ExprOp>> = vec![
        vec![ExprOp::LoadMouseX, ExprOp::LoadMouseY, ExprOp::Bin(0x2b)],
        vec![ExprOp::LoadCountCode(7), ExprOp::ConstI32(1), ExprOp::Bin(0x3d)],
        vec![ExprOp::StrVarEqLit {
            var: 30,
            span: 2,
            ne: false,
        }],
        vec![ExprOp::StrVarEqVar {
            lhs: 30,
            rhs: 31,
            ne: true,
        }],
        vec![
            ExprOp::ConstI32(0),
            ExprOp::StrSysEqVar {
                which: 3,
                var: 32,
                ne: false,
            },
            ExprOp::ConstI32(1),
            ExprOp::Bin(0x3d),
        ],
        vec![ExprOp::ConstPool(1), ExprOp::LoadVar(at(5)), ExprOp::Bin(0x2a)],
        vec![
            ExprOp::ConstI32(1),
            ExprOp::LoadSysArr { id: 4, dims: 1 },
            ExprOp::ConstI32(1),
            ExprOp::LoadPflg,
            ExprOp::Bin(0x26),
        ],
    ];
    for (ci, code) in cases.iter().enumerate() {
        let stmt = yu_vm::vm::plan::aot::lower(
            yu_vm::vm::plan::Op {
                opcode: 5,
                plan: Plan::LetScalar {
                    var: at(99),
                    op: 0,
                    value: ExprRef::Code {
                        start: 0,
                        len: code.len() as u16,
                    },
                },
            },
            code,
        );
        let stmt = stmt.unwrap_or_else(|| panic!("case {ci} failed"));
        assert_eq!(stmt.sink, Sink::Assign(99, 0));
        assert!(stmt.result < stmt.regs.len());
    }

    let underflow = yu_vm::vm::plan::aot::lower(
        yu_vm::vm::plan::Op {
            opcode: 5,
            plan: Plan::LetScalar {
                var: at(99),
                op: 0,
                value: ExprRef::Code { start: 0, len: 1 },
            },
        },
        &[ExprOp::LoadArrN { var: at(10), dims: 2 }],
    );
    assert!(underflow.is_none());
}

#[test]
fn emit_notes_screen_label_sites_inside_blocks() {
    let op = scalar(ExprRef::Const(1));
    let body = yu_vm::vm::plan::aot::block(&[op, op, op], &[], 0);
    let mut with_labels = String::new();
    yu_vm::vm::plan::aot::emit(&mut with_labels, 3, 5, &body, &BTreeSet::from([5, 7]));
    assert_eq!(with_labels.matches("vm.note_screen_site(3,").count(), 2);
    assert!(with_labels.contains("vm.note_screen_site(3,5u32);"));
    assert!(with_labels.contains("vm.note_screen_site(3,7u32);"));

    let mut without_labels = String::new();
    yu_vm::vm::plan::aot::emit(&mut without_labels, 3, 5, &body, &BTreeSet::new());
    assert!(!without_labels.contains("note_screen_site"));
}
