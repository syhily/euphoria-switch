#![cfg(yu_aot)]
use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_vm::vm::LabelTarget;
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
use yu_vm::vm::plan::fuse_if_end_ops;
use yu_vm::vm::plan::int_binary;
use yu_vm::vm::plan::numbered_layers;
use yu_vm::vm::plan::push_i64_decimal;
use yu_vm::vm::plan::row_copy_plan;
use yu_vm::vm::plan::run;
use yu_vm::vm::plan::script;
use yu_vm::vm::plan::script::ScriptBuilder;
use yu_vm::vm::plan::skip_fused_if_end;

use super::scalar;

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
    let body = block(&[shift(1206), shift(1207), Op::GENERIC, shift(1208)], &[], 0);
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
    let ops = [cond, cond, scalar(ExprRef::Const(7)), Op::GENERIC, Op::GENERIC];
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
    assert!(
        installed
            .iter()
            .all(|(dispatch, _)| matches!(dispatch, Dispatch::Single(_)))
    );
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
    let selected = [
        (200_000, 0, 0, vec![stmt(Sink::Branch(2, 4, 0))]),
        (200_000, 0, 2, vec![stmt(Sink::Assign(1400, 0)), stmt(Sink::Blend)]),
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
