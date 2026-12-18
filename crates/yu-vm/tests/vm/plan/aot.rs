#![cfg(yu_aot)]
use yu_vm::value::{VarRef, VarSpace};
use yu_vm::vm::plan::aot::*;
use yu_vm::vm::plan::apply::Plan;
use yu_vm::vm::plan::expr::ExprOp;
use yu_vm::vm::plan::script::{enter_loop, ScriptBuilder};
use yu_vm::vm::plan::*;
use yu_vm::vm::{ExecState, LabelTarget};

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
    emit(
        &mut code,
        0,
        40,
        &[read(1, 1410), read(2, 1411), read(3, 1412)],
    );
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
    let exprs = [
        ExprOp::ConstI32(7),
        ExprOp::ConstI32(5),
        ExprOp::Bin(0x2b),
        ExprOp::Neg,
    ];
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
    assert_eq!(
        literal.regs[literal.result],
        Reg::StrArrLit(1193, 0, 4, true)
    );
    let input = branch(&[
        ExprOp::LoadVar(VarRef::new(VarSpace::At, 1499)),
        ExprOp::LoadVar(VarRef::new(VarSpace::At, 1500)),
        ExprOp::LoadArr2(VarRef::new(VarSpace::At, 1269)),
        ExprOp::LoadInp,
        ExprOp::ConstI32(0),
        ExprOp::Bin(62),
    ]);
    assert_eq!(input.regs[3], Reg::Input(2));
    let key = branch(&[
        ExprOp::LoadKeyCode(18),
        ExprOp::ConstI32(0),
        ExprOp::Bin(62),
    ]);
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
        assert!(generated.contains("if vm.other.is_some(){return None;}crate::sysvar::read(vm,st,VarRef::new(VarSpace::At,91),&[]).ok()?.as_int()?"));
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
        emit_fragmented_statement(
            &mut generated,
            67,
            161,
            &body[1],
            &mut BlockValues::default(),
        );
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
        assert!(generated.contains("cg(vm,st,0,41,10,3,20,2,30,4,255)?;"));
        assert!(generated.contains("st.pc=42;"));
        generated.clear();
        emit_fragmented_statement(&mut generated, 0, 41, &body[1], &mut BlockValues::default());
        assert!(generated.contains("cg(vm,st,0,41,10,3,20,2,30,4,255)?;"));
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
    let ops = [
        scalar(ExprRef::Const(7)),
        varinfo,
        scalar(ExprRef::Const(9)),
    ];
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

#[test]
fn shift_block_reuses_position_and_stops_at_generic_commands() {
    let shift = |id| Op {
        opcode: 42,
        plan: Plan::Shift {
            var: VarRef::new(VarSpace::At, id),
            pos: 1489,
            push: true,
        },
    };
    let body = block(
        &[shift(1206), shift(1207), Op::GENERIC, shift(1208)],
        &[],
        0,
    );
    assert_eq!(body.len(), 2);
    assert!(matches!(body[1].sink, Sink::Shift(1207, false, true)));
    #[cfg(not(target_os = "horizon"))]
    {
        let mut code = String::new();
        emit(&mut code, 0, 0, &body);
        assert_eq!(code.matches("vm.store.scalar_int(at(1489))?").count(), 1);
        assert_eq!(code.matches("shift_1d(").count(), 2);
    }
}

#[cfg(yu_aot)]
#[test]
fn translated_target_disables_transitive_links_but_keeps_valid_blocks() {
    let cond = Op {
        opcode: 9,
        plan: Plan::If {
            cond: ExprRef::Const(1),
            else_pc: 0,
            end_pc: 4,
            fused_end_opcode: 0,
        },
    };
    let ops = [
        cond,
        cond,
        scalar(ExprRef::Const(7)),
        Op::GENERIC,
        Op::GENERIC,
    ];
    let builder = ScriptBuilder::default();
    let single: Native = |_, _| Some(());
    let linked: Link = |_, _, _| Flow::Next;
    let ir = [0, 1, 2].map(|pc| format!("{:?}", native_block(&ops, &builder, &[], pc)));
    let entries: [Entry; 3] = [
        (0, &ir[0], single, Some((linked, &[1]))),
        (1, &ir[1], single, Some((linked, &[2]))),
        (2, &ir[2], single, None),
    ];
    let original = install_entries(&entries, &mut ops.clone(), &builder, &[]);
    assert!(matches!(original[0].0, Dispatch::Linked(_)));
    let mut translated = ops;
    translated[2].plan = Plan::Generic;
    let installed = install_entries(&entries, &mut translated, &builder, &[]);
    assert_eq!(installed.len(), 2);
    assert!(installed
        .iter()
        .all(|(dispatch, _)| matches!(dispatch, Dispatch::Single(_))));
    assert!(matches!(translated[2].plan, Plan::Generic));
}

#[test]
fn local_return_sites_follow_only_static_same_script_calls() {
    let target = |script_id| LabelTarget {
        script_id,
        pc: 20,
        base_a: 0,
        base_b: 0,
    };
    let call = |script_id| CallPlan {
        target: target(script_id),
        args_start: 0,
        args_len: 0,
    };
    let ops = [
        Op {
            opcode: 29,
            plan: Plan::Gosub(0),
        },
        Op {
            opcode: 29,
            plan: Plan::Gosub(1),
        },
        Op::GENERIC,
    ];
    let builder = ScriptBuilder {
        calls: vec![call(0), call(1)],
        ..ScriptBuilder::default()
    };
    assert_eq!(local_return_sites(0, &ops, &builder), [1].into());
}

#[test]
fn static_if_control_ends_cover_else_and_blend() {
    let op = |plan| Op { opcode: 1, plan };
    let ops = [
        op(Plan::If {
            cond: ExprRef::Const(1),
            else_pc: 2,
            end_pc: 5,
            fused_end_opcode: 0,
        }),
        Op::GENERIC,
        op(Plan::ElseCond {
            cond: ExprRef::Const(0),
            next_pc: 4,
        }),
        Op::GENERIC,
        op(Plan::IfBlend),
        op(Plan::IfEnd),
    ];
    assert_eq!(if_control_ends(&ops), [(2, 5), (4, 5)].into());
}

#[cfg(not(target_os = "horizon"))]
#[test]
fn links_use_the_last_statements_static_if_end() {
    let stmt = |sink| Statement {
        opcode: 7,
        regs: Vec::new(),
        result: 0,
        sink,
    };
    let selected = vec![
        (200_000, 0, 0, vec![stmt(Sink::Branch(2, 4, 0))]),
        (
            200_000,
            0,
            2,
            vec![stmt(Sink::Assign(1400, 0)), stmt(Sink::Blend)],
        ),
        (200_000, 0, 4, vec![stmt(Sink::EndIf)]),
        (200_000, 0, 5, vec![stmt(Sink::Else(0))]),
        (200_000, 0, 7, vec![stmt(Sink::EndIf)]),
    ];
    let mut blend_code = String::new();
    let blend_links = emit_links(
        &mut blend_code,
        &selected[..3],
        &[((0, 3), 4)].into(),
        &std::collections::BTreeMap::new(),
        &std::collections::BTreeMap::new(),
    );
    assert_eq!(blend_links.get(&(0, 2)), Some(&vec![4]));
    assert!(blend_code.contains("fn link_0_2"));
    assert!(blend_code.contains("4=>c.step(vm,st,0,4,7,block_0_4)"));
    let mut else_code = String::new();
    let else_links = emit_links(
        &mut else_code,
        &selected[3..],
        &[((0, 5), 7)].into(),
        &std::collections::BTreeMap::new(),
        &std::collections::BTreeMap::new(),
    );
    assert_eq!(else_links.get(&(0, 5)), Some(&vec![7]));
    assert!(else_code.contains("fn link_0_5"));
    assert!(else_code.contains("7=>c.step(vm,st,0,7,7,block_0_7)"));
}

#[test]
fn multi_value_return_uses_shared_native_sink() {
    let ret = Op {
        opcode: 7,
        plan: Plan::Return {
            rets_start: 3,
            rets_len: 2,
        },
    };
    let ops = [scalar(ExprRef::Const(7)), ret, scalar(ExprRef::Const(9))];
    let body = block(&ops, &[], 0);
    assert_eq!(body.len(), 2);
    assert!(matches!(body[1].sink, Sink::Return(3, 2)));
    #[cfg(not(target_os = "horizon"))]
    {
        let mut generated = String::new();
        emit(&mut generated, 0, 40, &body);
        assert!(generated.contains("ret(vm,st,0,3,2)?;"));
        generated.clear();
        emit_fragmented_statement(&mut generated, 0, 41, &body[1], &mut BlockValues::default());
        assert!(generated.contains("ret(vm,st,0,3,2)?;"));
    }
}

#[cfg(not(target_os = "horizon"))]
#[test]
fn return_links_resume_every_selected_local_call_site() {
    let stmt = |sink| Statement {
        opcode: 7,
        regs: Vec::new(),
        result: 0,
        sink,
    };
    let selected = vec![
        (200_000, 0, 5, vec![stmt(Sink::Assign(1400, 0))]),
        (200_000, 0, 10, vec![stmt(Sink::Return(0, 1))]),
        (200_000, 0, 15, vec![stmt(Sink::EndIf)]),
    ];
    let return_sites = [(0, [5, 15, 20].into())].into();
    let mut generated = String::new();
    let links = emit_links(
        &mut generated,
        &selected,
        &std::collections::BTreeMap::new(),
        &return_sites,
        &std::collections::BTreeMap::new(),
    );
    assert_eq!(links.get(&(0, 10)), Some(&vec![5, 15]));
    assert!(generated.contains("fn link_0_10"));
    assert!(generated.contains("5=>c.step(vm,st,0,5,7,block_0_5)"));
    assert!(generated.contains("15=>c.step(vm,st,0,15,7,block_0_15)"));
    assert!(!generated.contains("block_0_20"));
}

#[cfg(not(target_os = "horizon"))]
#[test]
fn call_links_enter_only_selected_same_script_callees() {
    let stmt = |sink| Statement {
        opcode: 7,
        regs: Vec::new(),
        result: 0,
        sink,
    };
    let selected = vec![
        (200_000, 0, 5, vec![stmt(Sink::Call(0))]),
        (200_000, 0, 10, vec![stmt(Sink::Call(1))]),
        (200_000, 0, 20, vec![stmt(Sink::EndIf)]),
    ];
    let target = |script_id| LabelTarget {
        script_id,
        pc: 20,
        base_a: 0,
        base_b: 0,
    };
    let call_targets = [((0, 5), target(0)), ((0, 10), target(1))].into();
    let mut generated = String::new();
    let links = emit_links(
        &mut generated,
        &selected,
        &std::collections::BTreeMap::new(),
        &std::collections::BTreeMap::new(),
        &call_targets,
    );
    assert_eq!(links.get(&(0, 5)), Some(&vec![20]));
    assert!(!links.contains_key(&(0, 10)));
    assert!(generated.contains("20=>c.step(vm,st,0,20,7,block_0_20)"));
    assert!(!generated.contains("20=>link_0_20"));
}

#[test]
fn native_blocks_end_before_effects_and_after_branches() {
    let set = scalar(ExprRef::Const(5));
    let cond = Op {
        opcode: 9,
        plan: Plan::If {
            cond: ExprRef::Var(VarRef::new(VarSpace::At, 1400)),
            else_pc: 0,
            end_pc: 4,
            fused_end_opcode: 10,
        },
    };
    let script = [
        set,
        cond,
        set,
        Op::GENERIC,
        Op {
            opcode: 10,
            plan: Plan::IfEnd,
        },
    ];
    assert_eq!(block(&script, &[], 0).len(), 2);
    assert_eq!(block(&script, &[], 2).len(), 1);
    assert!(block(&script, &[], 3).is_empty());
    assert_ne!(
        block(&script, &[], 0),
        block(&[scalar(ExprRef::Const(6)), cond], &[], 0)
    );
}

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
    assert_eq!(
        scan_false_iterations(&mut st, &[1, 1, 1, 1], 0x3d, Some(0)),
        3
    );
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
        let installed =
            install_entries(&entries, &mut installed_ops, &ScriptBuilder::default(), &[]);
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
    assert_eq!(
        generated
            .matches("write_scalar_int_op(at(1400),0,r0)")
            .count(),
        2
    );
    assert_eq!(
        generated.matches("vm.store.scalar_int(at(1400))?").count(),
        1
    );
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
