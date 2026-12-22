#![cfg(yu_aot)]
use yu_model::value::VarRef;
use yu_model::value::VarSpace;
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
fn adjacent_row_reads_keep_column_guards_after_prior_writes() {
    let read = |column, dst| Statement {
        opcode: 7,
        regs: vec![Reg::Load(1400), Reg::Imm(column), Reg::Cell(1300, 0, 1)],
        result: 2,
        sink: Sink::Declare(dst),
    };
    let mut code = String::new();
    emit(&mut code, 0, 40, &[read(1, 1410), read(2, 1411), read(3, 1412)]);
    assert_eq!(code.matches("int_row_window::<3>").count(), 1);
    assert_eq!(code.matches("None=>vm.store.array_int_2d").count(), 3);
    assert!(code.find("st.pc=41;").unwrap() < code.find("cells[1]").unwrap());
    assert!(code.find("st.pc=42;").unwrap() < code.find("cells[2]").unwrap());
    for dst in [1300, 1400] {
        code.clear();
        emit(&mut code, 0, 40, &[read(1, dst), read(2, 1411)]);
        assert!(!code.contains("int_row_window"));
    }
}

#[test]
fn constant_integer_expressions_fold_during_lowering() {
    let exprs = [ExprOp::ConstI32(7), ExprOp::ConstI32(5), ExprOp::Bin(0x2b), ExprOp::Neg];
    let stmt = lower(scalar(ExprRef::Code { start: 0, len: 4 }), &exprs).unwrap();
    assert_eq!(stmt.regs[stmt.result], Reg::Imm(-12));
    #[cfg(not(target_os = "horizon"))]
    {
        let mut generated = String::new();
        emit(&mut generated, 0, 0, &[stmt]);
        assert!(!generated.contains("int_binary("));
        assert!(!generated.contains("wrapping_neg"));
    }
}

#[test]
fn string_array_literal_input_key_and_system_conditions_lower_natively() {
    let branch = |exprs: &[ExprOp]| {
        let stmt = lower(
            Op {
                opcode: 30,
                plan: Plan::If {
                    cond: ExprRef::Code {
                        start: 0,
                        len: exprs.len() as u16,
                    },
                    else_pc: 0,
                    end_pc: 9,
                    fused_end_opcode: 0,
                },
            },
            exprs,
        )
        .unwrap();
        assert!(matches!(stmt.sink, Sink::Branch(0, 9, 0)));
        stmt
    };
    let literal = branch(&[
        ExprOp::LoadVar(VarRef::new(VarSpace::At, 1583)),
        ExprOp::StrArr1EqLit {
            var: 1193,
            span: 4,
            ne: true,
        },
    ]);
    assert_eq!(literal.regs[literal.result], Reg::StrArrLit(1193, 0, 4, true));
    let input = branch(&[
        ExprOp::LoadVar(VarRef::new(VarSpace::At, 1499)),
        ExprOp::LoadVar(VarRef::new(VarSpace::At, 1500)),
        ExprOp::LoadArr2(VarRef::new(VarSpace::At, 1269)),
        ExprOp::LoadInp,
        ExprOp::ConstI32(0),
        ExprOp::Bin(62),
    ]);
    assert_eq!(input.regs[3], Reg::Input(2));
    let key = branch(&[ExprOp::LoadKeyCode(18), ExprOp::ConstI32(0), ExprOp::Bin(62)]);
    assert_eq!(key.regs[0], Reg::KeyCode(18));
    let system = branch(&[ExprOp::LoadSys(91)]);
    assert_eq!(system.regs[system.result], Reg::SysInt(91));
    #[cfg(not(target_os = "horizon"))]
    {
        let mut generated = String::new();
        emit(&mut generated, 0, 0, &[literal, input, key, system]);
        assert!(generated.contains("array_str_1d(VarRef::new(VarSpace::Dollar,1193),r"));
        assert!(generated.contains("vm.input.inp(r"));
        assert!(generated.contains("vm.input.counter_code(18i64)"));
        assert!(generated.contains("crate::sysvar::read(vm,st,VarRef::new(VarSpace::At,91),&[]).ok()?.as_int()?"));
        let mut values = BlockValues::default();
        values.live.insert(Reg::StrArrLit(1193, 0, 4, true), 7);
        values.live.insert(Reg::SysInt(1194), 8);
        values.commit(&Sink::Shift(1193, true, true), &[0], 0);
        assert!(!values.live.contains_key(&Reg::StrArrLit(1193, 0, 4, true)));
        values.commit(&Sink::Assign(1195, 0), &[0], 0);
        assert!(!values.live.contains_key(&Reg::SysInt(1194)));
    }
}

#[test]
fn string_parts_stay_in_native_blocks_and_advance_pc() {
    let string = |declare| Op {
        opcode: 73,
        plan: if declare {
            Plan::DeclareStrParts {
                var: VarRef::new(VarSpace::Dollar, 1500),
                start: 3,
                len: 3,
            }
        } else {
            Plan::LetStrParts {
                var: VarRef::new(VarSpace::Dollar, 1500),
                start: 0,
                len: 3,
            }
        },
    };
    let ops = [
        scalar(ExprRef::Const(7)),
        string(false),
        string(true),
        scalar(ExprRef::Const(9)),
    ];
    let body = block(&ops, &[], 0);
    assert_eq!(body.len(), 4);
    assert!(matches!(
        body[1].sink,
        Sink::StrParts {
            var: 1500,
            start: 0,
            len: 3,
            declare: false
        }
    ));
    assert!(matches!(body[2].sink, Sink::StrParts { declare: true, .. }));
    #[cfg(not(target_os = "horizon"))]
    {
        let mut generated = String::new();
        emit(&mut generated, 67, 160, &body);
        assert!(generated.contains("str_parts(vm,st,67,1500,0,3,false)?;"));
        assert!(generated.contains("str_parts(vm,st,67,1500,3,3,true)?;"));
        assert!(generated.contains("st.pc=162;"));
        assert!(generated.contains("st.pc=163;"));
        generated.clear();
        emit_fragmented_statement(&mut generated, 67, 161, &body[1], &mut BlockValues::default());
        assert!(generated.contains("str_parts(vm,st,67,1500,0,3,false)?;"));
        assert!(generated.contains("st.pc=162;"));
    }
}

#[test]
fn compiled_cg_stays_in_native_blocks_and_advances_pc() {
    let cg = Op {
        opcode: 1,
        plan: Plan::Cg {
            id_start: 10,
            id_len: 3,
            idno_start: 20,
            idno_len: 2,
            args_start: 30,
            args_len: 4,
            file_slot: u8::MAX,
        },
    };
    let ops = [scalar(ExprRef::Const(7)), cg, scalar(ExprRef::Const(9))];
    let body = block(&ops, &[], 0);
    assert_eq!(body.len(), 3);
    assert!(matches!(
        body[1].sink,
        Sink::Cg {
            id_start: 10,
            id_len: 3,
            idno_start: 20,
            idno_len: 2,
            args_start: 30,
            args_len: 4,
            file_slot: u8::MAX,
        }
    ));
    #[cfg(not(target_os = "horizon"))]
    {
        let mut generated = String::new();
        emit(&mut generated, 0, 40, &body);
        assert!(generated.contains("cg(vm,st,0,41,CompiledCgSpans{id_start:10,id_len:3,idno_start:20,idno_len:2,args_start:30,args_len:4,file_slot:255})?;"));
        assert!(generated.contains("st.pc=42;"));
        generated.clear();
        emit_fragmented_statement(&mut generated, 0, 41, &body[1], &mut BlockValues::default());
        assert!(generated.contains("cg(vm,st,0,41,CompiledCgSpans{id_start:10,id_len:3,idno_start:20,idno_len:2,args_start:30,args_len:4,file_slot:255})?;"));
        assert!(generated.contains("st.pc=42;"));
    }
}

#[test]
fn compiled_cgact_stays_in_native_blocks_and_advances_pc() {
    let cgact = Op {
        opcode: 2,
        plan: Plan::CgAct(7),
    };
    let ops = [scalar(ExprRef::Const(7)), cgact, scalar(ExprRef::Const(9))];
    let body = block(&ops, &[], 0);
    assert_eq!(body.len(), 3);
    assert!(matches!(body[1].sink, Sink::CgAct(7)));
    #[cfg(not(target_os = "horizon"))]
    {
        let mut generated = String::new();
        emit(&mut generated, 0, 40, &body);
        assert!(generated.contains("cgact(vm,st,0,41,"));
        assert!(generated.contains("st.pc=42;"));
        generated.clear();
        emit_fragmented_statement(&mut generated, 0, 41, &body[1], &mut BlockValues::default());
        assert!(generated.contains("cgact(vm,st,0,41,"));
        assert!(generated.contains("st.pc=42;"));
    }
}

#[test]
fn compiled_varinfo_stays_in_native_blocks_and_advances_pc() {
    let varinfo = Op {
        opcode: 2,
        plan: Plan::VarInfo(7),
    };
    let ops = [scalar(ExprRef::Const(7)), varinfo, scalar(ExprRef::Const(9))];
    let body = block(&ops, &[], 0);
    assert_eq!(body.len(), 3);
    assert!(matches!(body[1].sink, Sink::VarInfo(7)));
    #[cfg(not(target_os = "horizon"))]
    {
        let mut generated = String::new();
        emit(&mut generated, 0, 40, &body);
        assert!(generated.contains("varinfo(vm,st,0,41,7)?;"));
        assert!(generated.contains("st.pc=42;"));
        generated.clear();
        emit_fragmented_statement(&mut generated, 0, 41, &body[1], &mut BlockValues::default());
        assert!(generated.contains("varinfo(vm,st,0,41,7)?;"));
        assert!(generated.contains("st.pc=42;"));
    }
}
