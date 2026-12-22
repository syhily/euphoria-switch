#![cfg(yu_aot)]
use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_vm::vm::ExecState;
use yu_vm::vm::plan::CallArg;
use yu_vm::vm::plan::CallArgExpr;
use yu_vm::vm::plan::CallPlan;
use yu_vm::vm::plan::CgArg;
use yu_vm::vm::plan::CompiledScript;
use yu_vm::vm::plan::DirectExpr;
use yu_vm::vm::plan::ExprOp;
use yu_vm::vm::plan::ExprRef;
use yu_vm::vm::plan::IntExpr;
use yu_vm::vm::plan::NumberedLayers;
use yu_vm::vm::plan::Op;
use yu_vm::vm::plan::Plan;
use yu_vm::vm::plan::RowCopy;
use yu_vm::vm::plan::ScriptBuilder;
use yu_vm::vm::plan::StrPart;
use yu_vm::vm::plan::VarInfoPlan;
use yu_vm::vm::plan::aot;
use yu_vm::vm::plan::aot::BlockValues;
use yu_vm::vm::plan::aot::Chain;
use yu_vm::vm::plan::aot::Dispatch;
use yu_vm::vm::plan::aot::Entry;
use yu_vm::vm::plan::aot::Flow;
use yu_vm::vm::plan::aot::Link;
use yu_vm::vm::plan::aot::Native;
use yu_vm::vm::plan::aot::NativeChainRun;
use yu_vm::vm::plan::aot::Reg;
use yu_vm::vm::plan::aot::Sink;
use yu_vm::vm::plan::aot::Statement;
use yu_vm::vm::plan::aot::block;
use yu_vm::vm::plan::aot::emit;
use yu_vm::vm::plan::aot::emit_fragmented_statement;
use yu_vm::vm::plan::aot::emit_links;
use yu_vm::vm::plan::aot::guarded_scan;
use yu_vm::vm::plan::aot::if_control_ends;
use yu_vm::vm::plan::aot::install_entries;
use yu_vm::vm::plan::aot::is_fragmented_loop;
use yu_vm::vm::plan::aot::local_return_sites;
use yu_vm::vm::plan::aot::loop_fill_native;
use yu_vm::vm::plan::aot::loop_frames;
use yu_vm::vm::plan::aot::loop_segments;
use yu_vm::vm::plan::aot::lower;
use yu_vm::vm::plan::aot::native_block;
use yu_vm::vm::plan::aot::next_loop;
use yu_vm::vm::plan::aot::scan_false_iterations;
use yu_vm::vm::plan::aot::start_loop;
use yu_vm::vm::plan::aot::transfer_row_native;
use yu_vm::vm::plan::apply;
use yu_vm::vm::plan::apply::Plan;
use yu_vm::vm::plan::archive;
use yu_vm::vm::plan::compile;
use yu_vm::vm::plan::enter_loop;
use yu_vm::vm::plan::expr;
use yu_vm::vm::plan::expr::ExprOp;
use yu_vm::vm::plan::fuse_if_end_ops;
use yu_vm::vm::plan::int_binary;
use yu_vm::vm::plan::numbered_layers;
use yu_vm::vm::plan::push_i64_decimal;
use yu_vm::vm::plan::row_copy_plan;
use yu_vm::vm::plan::run;
use yu_vm::vm::plan::script;
use yu_vm::vm::plan::script::ScriptBuilder;
use yu_vm::vm::plan::script::enter_loop;
use yu_vm::vm::plan::skip_fused_if_end;

use super::scalar;

#[cfg(not(target_os = "horizon"))]
#[test]
fn guarded_array_scan_requires_a_single_false_edge_to_loop_end() {
    let op = |plan| Op { opcode: 7, plan };
    let mut ops = [
        op(Plan::Loop {
            limit: ExprRef::Const(5),
            end_pc: 4,
        }),
        op(Plan::If {
            cond: ExprRef::Code { start: 0, len: 4 },
            else_pc: 0,
            end_pc: 3,
            fused_end_opcode: 7,
        }),
        Op::GENERIC,
        op(Plan::IfEnd),
        op(Plan::LoopEnd),
    ];
    let exprs = [
        ExprOp::LoadLc,
        ExprOp::LoadArr1(VarRef::new(VarSpace::At, 12)),
        ExprOp::ConstI32(0),
        ExprOp::Bin(0x3d),
    ];
    let generated = |ops: &[Op]| {
        let mut code = String::new();
        emit(&mut code, 0, 0, &block(ops, &exprs, 0));
        code
    };
    assert!(generated(&ops).contains("scan_prefix"));
    ops[4] = Op::GENERIC;
    assert!(!generated(&ops).contains("scan_prefix"));
    ops[4] = op(Plan::LoopEnd);
    if let Plan::If { else_pc, .. } = &mut ops[1].plan {
        *else_pc = 2;
    }
    assert!(!generated(&ops).contains("scan_prefix"));
}

#[test]
fn guarded_scan_forwards_only_a_plain_loop_counter_assignment() {
    let op = |plan| Op { opcode: 7, plan };
    let mut ops = [
        op(Plan::Loop {
            limit: ExprRef::Const(3),
            end_pc: 5,
        }),
        scalar(ExprRef::Code { start: 0, len: 1 }),
        op(Plan::If {
            cond: ExprRef::Code { start: 1, len: 4 },
            else_pc: 0,
            end_pc: 4,
            fused_end_opcode: 7,
        }),
        Op::GENERIC,
        op(Plan::IfEnd),
        op(Plan::LoopEnd),
    ];
    let mut exprs = [
        ExprOp::LoadLc,
        ExprOp::LoadVar(VarRef::new(VarSpace::At, 1400)),
        ExprOp::LoadArr1(VarRef::new(VarSpace::At, 12)),
        ExprOp::ConstI32(0),
        ExprOp::Bin(0x3e),
    ];
    assert!(guarded_scan(&ops, &exprs, 0).is_some());
    exprs[1] = ExprOp::LoadVar(VarRef::new(VarSpace::At, 1401));
    assert!(guarded_scan(&ops, &exprs, 0).is_none());
    exprs[1] = ExprOp::LoadLc;
    assert!(guarded_scan(&ops, &exprs, 0).is_some());
    ops[1] = scalar(ExprRef::Const(1));
    assert!(guarded_scan(&ops, &exprs, 0).is_none());
}

#[test]
fn scan_stops_before_match_and_preserves_outer_loop() {
    let mut st = ExecState::new(0, 1);
    enter_loop(&mut st, 0, 20, 5).unwrap();
    st.pc = 4;
    enter_loop(&mut st, 3, 8, 3).unwrap();
    assert_eq!(scan_false_iterations(&mut st, &[2, 1], 0x3c, None), 0);
    assert_eq!(scan_false_iterations(&mut st, &[2, 1, 2, 4], 0x3c, None), 2);
    assert_eq!((st.pc, st.loops[1].counter), (4, 3));
    st.loops[1].counter = 1;
    assert_eq!(scan_false_iterations(&mut st, &[1, 1, 1, 1], 0x3d, Some(0)), 3);
    assert_eq!((st.pc, st.loops.len(), st.loops[0].counter), (9, 1, 1));
    enter_loop(&mut st, 9, 14, 0).unwrap();
    assert_eq!(scan_false_iterations(&mut st, &[0], 0x3d, Some(0)), 0);
    assert_eq!(st.pc, 14);
}

#[test]
fn straight_line_block_stops_before_an_independently_compiled_loop() {
    let ops = [
        scalar(ExprRef::Const(4)),
        Op {
            opcode: 41,
            plan: Plan::Loop {
                limit: ExprRef::Const(3),
                end_pc: 3,
            },
        },
        scalar(ExprRef::Const(7)),
        Op {
            opcode: 44,
            plan: Plan::LoopEnd,
        },
    ];
    assert_eq!(block(&ops, &[], 0).len(), 1);
    assert_eq!(block(&ops, &[], 1).len(), 3);
}

#[test]
fn structured_loop_includes_the_back_edge_and_checks_nested_branches() {
    let op = |plan| Op { opcode: 1, plan };
    let mut ops = [
        op(Plan::Loop {
            limit: ExprRef::Const(5),
            end_pc: 5,
        }),
        scalar(ExprRef::Const(1)),
        op(Plan::If {
            cond: ExprRef::Const(1),
            else_pc: 0,
            end_pc: 4,
            fused_end_opcode: 1,
        }),
        scalar(ExprRef::Var(VarRef::new(VarSpace::At, 1400))),
        op(Plan::IfEnd),
        op(Plan::LoopEnd),
    ];
    assert_eq!(block(&ops, &[], 0).len(), 6);
    ops[3] = op(Plan::Gosub(0));
    #[cfg(not(target_os = "horizon"))]
    assert!(is_fragmented_loop(&block(&ops, &[], 0)));
    ops[3] = op(Plan::Loop {
        limit: ExprRef::Const(1),
        end_pc: 5,
    });
    assert_eq!(block(&ops, &[], 0).len(), 1);
    ops[3] = scalar(ExprRef::Const(2));
    ops[5] = Op::GENERIC;
    assert_eq!(block(&ops, &[], 0).len(), 1);
}

#[test]
fn host_commands_split_a_loop_without_splitting_its_back_edge() {
    let ops = [
        Op {
            opcode: 41,
            plan: Plan::Loop {
                limit: ExprRef::Const(5),
                end_pc: 4,
            },
        },
        scalar(ExprRef::Const(1)),
        Op::GENERIC,
        scalar(ExprRef::Const(2)),
        Op {
            opcode: 44,
            plan: Plan::LoopEnd,
        },
    ];
    let body = block(&ops, &[], 0);
    assert_eq!(body.len(), 5);
    assert!(body.iter().any(|stmt| stmt.sink == Sink::Barrier));
    assert_eq!(loop_segments(&body), vec![(1, 2), (3, 4), (4, 5)]);
    #[cfg(not(target_os = "horizon"))]
    {
        let mut generated = String::new();
        emit(&mut generated, 0, 0, &body);
        assert_eq!(generated.matches("start_loop(").count(), 1);
        assert_eq!(generated.matches("next_loop(").count(), 1);
        assert!(generated.contains("match st.pc"));
        assert!(generated.contains("frame.limit<0"));
        assert!(generated.contains("frame.body_pc==1 && frame.end_pc==4"));
    }
    #[cfg(yu_aot)]
    {
        let single: Native = |_, _| Some(());
        let expected = format!("{body:?}");
        let entries = [(0, expected.as_str(), single, None)];
        let mut installed_ops = ops;
        let installed = install_entries(&entries, &mut installed_ops, &ScriptBuilder::default(), &[]);
        assert_eq!(installed.len(), 4);
        for pc in [0, 1, 3, 4] {
            assert!(matches!(installed_ops[pc].plan, Plan::Native(_)));
        }
        assert!(matches!(installed_ops[2].plan, Plan::Generic));
        assert_eq!(installed_ops[2].opcode, Op::GENERIC.opcode);
    }
}

#[test]
fn nested_loop_uses_the_innermost_frame_at_each_native_segment() {
    let op = |plan| Op { opcode: 1, plan };
    let ops = [
        op(Plan::Loop {
            limit: ExprRef::Const(2),
            end_pc: 6,
        }),
        scalar(ExprRef::Const(1)),
        op(Plan::Loop {
            limit: ExprRef::Const(3),
            end_pc: 4,
        }),
        Op::GENERIC,
        op(Plan::LoopEnd),
        scalar(ExprRef::Const(2)),
        op(Plan::LoopEnd),
    ];
    let body = block(&ops, &[], 0);
    assert_eq!(body.len(), 7);
    assert_eq!(body[2].sink, Sink::Loop(4));
    assert_eq!(body[3].sink, Sink::Barrier);
    assert_eq!(body[4].sink, Sink::EndLoop);
    assert_eq!(loop_segments(&body), vec![(1, 3), (4, 5), (5, 6), (6, 7)]);
    let frames = loop_frames(0, &body);
    assert_eq!(frames[2], Some((1, 6)));
    assert_eq!(frames[4], Some((3, 4)));
    assert_eq!(frames[5], Some((1, 6)));
    #[cfg(not(target_os = "horizon"))]
    {
        let mut generated = String::new();
        emit(&mut generated, 0, 0, &body);
        assert!(generated.contains("frame.body_pc==3 && frame.end_pc==4"));
        assert_eq!(generated.matches("start_loop(").count(), 2);
        assert_eq!(generated.matches("next_loop(").count(), 2);
    }
}

#[cfg(not(target_os = "horizon"))]
#[test]
fn reused_index_and_arithmetic_follow_array_and_index_writes() {
    let idx = VarRef::new(VarSpace::At, 1401);
    let array = VarRef::new(VarSpace::At, 1402);
    let exprs = [
        ExprOp::LoadVar(idx),
        ExprOp::LoadArr1(array),
        ExprOp::ConstI32(1),
        ExprOp::Bin(0x2b),
        ExprOp::LoadVar(idx),
        ExprOp::ConstI32(5),
    ];
    let read = scalar(ExprRef::Code { start: 0, len: 4 });
    let write = Op {
        opcode: 7,
        plan: Plan::LetArray {
            var: array,
            dims: 1,
            op: 0,
            code_len: 2,
            code_start: 4,
        },
    };
    let bump = Op {
        opcode: 7,
        plan: Plan::LetScalar {
            var: idx,
            op: 1,
            value: ExprRef::Const(1),
        },
    };
    let mut code = String::new();
    emit(
        &mut code,
        0,
        0,
        &block(&[read, read, write, read, bump, read], &exprs, 0),
    );
    assert_eq!(code.matches("vm.store.scalar_int(at(1401))?").count(), 2);
    assert_eq!(code.matches("vm.store.array_int_1d(at(1402)").count(), 2);
    assert_eq!(code.matches("int_binary(").count(), 3);
}
