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
use yu_vm::vm::plan::skip_fused_if_end;

use super::scalar;

#[cfg(not(target_os = "horizon"))]
#[test]
fn scalar_forwarding_stops_after_a_compound_update() {
    let var = VarRef::new(VarSpace::At, 1400);
    let ops = [
        scalar(ExprRef::Const(3)),
        scalar(ExprRef::Var(var)),
        Op {
            opcode: 7,
            plan: Plan::LetScalar {
                var,
                op: 1,
                value: ExprRef::Const(4),
            },
        },
        scalar(ExprRef::Var(var)),
    ];
    let mut generated = String::new();
    emit(&mut generated, 0, 0, &block(&ops, &[], 0));
    assert_eq!(generated.matches("write_scalar_int_op(at(1400),0,r0)").count(), 2);
    assert_eq!(generated.matches("vm.store.scalar_int(at(1400))?").count(), 1);
}

#[cfg(yu_aot)]
#[test]
fn loop_back_edge_and_zero_limit_restore_outer_loop() {
    let mut st = ExecState::new(0, 4);
    st.base_a = 2;
    start_loop(&mut st, 4, 10, 2).unwrap();
    start_loop(&mut st, 5, 8, 0).unwrap();
    assert_eq!(st.pc, 8);
    next_loop(&mut st, 9).unwrap();
    assert_eq!((st.pc, st.loops.len()), (9, 1));
    st.base_a = 0;
    next_loop(&mut st, 11).unwrap();
    assert_eq!((st.pc, st.base_a, st.loops[0].counter), (5, 2, 2));
    next_loop(&mut st, 11).unwrap();
    assert!(st.loops.is_empty());
    assert_eq!(st.pc, 11);
}

#[test]
fn pure_reads_share_registers_only_within_a_statement() {
    let load = ExprOp::LoadVar(VarRef::new(VarSpace::At, 1400));
    let set = scalar(ExprRef::Code { start: 0, len: 3 });
    let body = block(&[set, set], &[load, load, ExprOp::Bin(0x2b)], 0);
    assert_eq!(body.len(), 2);
    for stmt in body {
        assert_eq!(stmt.regs, [Reg::Load(1400), Reg::Binary(0x2b, 0, 0)]);
    }
    let system = scalar(ExprRef::Code { start: 0, len: 1 });
    let exprs = [ExprOp::LoadSys(1)];
    let body = block(&[system, system], &exprs, 0);
    assert_eq!(body.len(), 2);
    #[cfg(not(target_os = "horizon"))]
    {
        let mut generated = String::new();
        emit(&mut generated, 0, 0, &body);
        assert_eq!(generated.matches("sysvar::read(").count(), 2);
    }
    assert!(lower(set, &[load, ExprOp::Bin(0x2b), load]).is_none());
}
