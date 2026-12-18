use yu_vm::value::{ElemType, Value, VarRef, VarSpace};
use yu_vm::vm::plan::ExprOp::*;
use yu_vm::vm::{ExecState, IfFrame};
mod aot;
mod archive;
use yu_test_support::repo_str;

use yu_vm::vm::plan::*;

#[test]
fn push_i64_decimal_matches_std() {
    for &v in &[0i64, 1, -1, 42, -9999, i64::MAX, i64::MIN] {
        let mut buf = Vec::new();
        push_i64_decimal(&mut buf, v);
        assert_eq!(buf, v.to_string().into_bytes());
    }
}

#[test]
fn int_binary_matches_expr_binary() {
    let ops = [
        0x21u8, 0x25, 0x26, 0x2a, 0x2b, 0x2d, 0x2f, 0x3c, 0x3d, 0x3e, 0x41, 0x4f, 0x53, 0x5a, 0x5e,
        0x7c,
    ];
    let vals = [-7i64, -1, 0, 1, 2, 13];
    for &op in &ops {
        for &a in &vals {
            for &b in &vals {
                let expected =
                    match yu_vm::expr::binary(op, &Value::Int(a), &Value::Int(b)).unwrap() {
                        Value::Int(v) => v,
                        other => panic!("expected int, got {other:?}"),
                    };
                assert_eq!(int_binary(op, a, b), expected, "op={op:#x} a={a} b={b}");
            }
        }
    }
}

#[test]
fn loop_limit_below_minus_one_runs_once_like_the_0474_loopend() {
    let evidence = repo_str!("/reverse/evidence/flow_command_vectors.flat.tsv");
    let field = |path: &str| {
        evidence
            .lines()
            .find_map(|line| {
                line.strip_prefix(path)
                    .and_then(|rest| rest.strip_prefix('\t'))
            })
            .unwrap_or_else(|| panic!("missing {path}"))
    };
    assert_eq!(field("loop_-2.limit"), "-2");
    assert_eq!(field("loop_-2.counter"), "1");
    assert_eq!(field("loop_-2.pc"), "256");
    assert_eq!(field("loop_0.limit"), "0");
    for limit in [-2, -3, i64::MIN] {
        let mut st = ExecState::new(0, 0);
        enter_loop(&mut st, 0, 9, limit).unwrap();
        assert_eq!((st.loops[0].limit, st.loops[0].counter), (1, 1));
    }
    for (limit, counter, expected) in [
        (-1, i64::MAX, true),
        (3, 3, true),
        (3, 4, false),
        (0, 1, false),
        (1, 1, true),
        (1, 2, false),
        (-2, 1, false),
    ] {
        assert_eq!(
            yu_vm::vm::loop_continues(limit, counter),
            expected,
            "limit {limit} counter {counter}"
        );
    }
    let mut st = ExecState::new(0, 0);
    enter_loop(&mut st, 0, 9, -1).unwrap();
    assert_eq!(st.loops[0].limit, -1);
    enter_loop(&mut st, 0, 9, 0).unwrap();
    assert_eq!((st.loops[1].limit, st.pc), (0, 9));
}

#[test]
fn row_copy_requires_matching_columns_and_validates_all_arrays_before_writing() {
    let [index, dst, src, a, b] =
        [1300, 1301, 1302, 1303, 1304].map(|id| VarRef::new(VarSpace::At, id));
    let mut exprs = vec![LoadLc, ConstI32(1), Bin(0x2d)];
    let mut ops = vec![
        Op {
            opcode: 1,
            plan: Plan::Loop {
                limit: ExprRef::Const(8),
                end_pc: 4,
            },
        },
        Op {
            opcode: 2,
            plan: Plan::LetScalar {
                var: index,
                op: 0,
                value: ExprRef::Code { start: 0, len: 3 },
            },
        },
    ];
    for var in [a, b] {
        ops.push(Op {
            opcode: 2,
            plan: Plan::LetArray {
                var,
                dims: 2,
                op: 0,
                code_start: exprs.len() as u32,
                code_len: 5,
            },
        });
        exprs.extend([
            LoadVar(dst),
            LoadVar(index),
            LoadVar(src),
            LoadVar(index),
            LoadArr2(var),
        ]);
    }
    ops.push(Op {
        opcode: 3,
        plan: Plan::LoopEnd,
    });
    let mut store = yu_vm::value::VariableStore::new();
    for (var, val) in [(index, -1), (src, 0), (dst, 1)] {
        store.declare(var, ElemType::Int, &[], &Value::Int(val));
    }
    store.declare(a, ElemType::Int, &[2, 8], &Value::Int(0));
    store.fill_2d_row_int(a, 0, 0, 8, 42);
    let plan = row_copy_plan(&ops, &exprs, 0).unwrap();
    assert!(!plan.apply(&mut store));
    assert_eq!(store.array_int_2d(a, 1, 0), Some(0));
    assert_eq!(store.scalar_int(index), Some(-1));
    store.declare(b, ElemType::Int, &[2, 8], &Value::Int(0));
    let before = store.generation();
    assert!(plan.apply(&mut store));
    assert_eq!(store.generation() - before, 24);
    assert_eq!(store.array_int_2d(a, 1, 7), Some(42));
    assert_eq!(store.scalar_int(index), Some(7));
    exprs[6] = LoadVar(dst);
    assert!(row_copy_plan(&ops, &exprs, 0).is_none());
}

#[test]
fn if_end_fusion_requires_direct_no_else_exit() {
    let if_op = |else_pc, end_pc| Op {
        opcode: 10,
        plan: Plan::If {
            cond: ExprRef::Const(0),
            else_pc,
            end_pc,
            fused_end_opcode: 0,
        },
    };
    let if_end = Op {
        opcode: 11,
        plan: Plan::IfEnd,
    };
    let mut eligible = vec![if_op(0, 1), if_end];
    fuse_if_end_ops(&mut eligible);
    assert!(matches!(
        eligible[0].plan,
        Plan::If {
            fused_end_opcode: 11,
            ..
        }
    ));

    let mut nonempty = vec![if_op(0, 2), Op::GENERIC, if_end];
    fuse_if_end_ops(&mut nonempty);
    assert!(matches!(
        nonempty[0].plan,
        Plan::If {
            fused_end_opcode: 11,
            ..
        }
    ));

    let mut with_else = vec![if_op(2, 1), if_end];
    fuse_if_end_ops(&mut with_else);
    assert!(matches!(
        with_else[0].plan,
        Plan::If {
            fused_end_opcode: 0,
            ..
        }
    ));

    let mut wrong_target = vec![if_op(0, 2), if_end, Op::GENERIC];
    fuse_if_end_ops(&mut wrong_target);
    assert!(matches!(
        wrong_target[0].plan,
        Plan::If {
            fused_end_opcode: 0,
            ..
        }
    ));

    let mut wrong_next = vec![if_op(0, 1), Op::GENERIC];
    fuse_if_end_ops(&mut wrong_next);
    assert!(matches!(
        wrong_next[0].plan,
        Plan::If {
            fused_end_opcode: 0,
            ..
        }
    ));
}

#[test]
fn fused_false_if_skips_stack_work_and_accounts_for_if_end() {
    let mut st = ExecState::new(0, 0);
    st.pc = 1;
    st.base_a = 1;
    st.if_stack.push(IfFrame {
        entry_pc: 0,
        end_pc: 20,
        base_a: 0,
        loop_depth: 0,
    });
    let mut hits = yu_vm::vm::CommandHits::new(12);

    assert!(!skip_fused_if_end(&mut st, &mut hits, &mut None, 1, 11));
    assert!(!skip_fused_if_end(&mut st, &mut hits, &mut None, 7, 11));
    assert_eq!((st.pc, hits.by_opcode[11]), (1, 0));
    let mut extra = Some(0);
    assert!(skip_fused_if_end(&mut st, &mut hits, &mut extra, 7, 11));
    assert_eq!(extra, Some(1));
    assert_eq!(st.pc, 8);
    assert_eq!(st.base_a, 1);
    assert_eq!(st.if_stack.len(), 1);
    assert_eq!(hits.by_opcode[11], 1);

    assert_eq!(hits.total, 1);
    let before = st.pc;
    assert!(!skip_fused_if_end(&mut st, &mut hits, &mut extra, 7, 0));
    assert_eq!(st.pc, before);
    assert_eq!(hits.by_opcode[11], 1);
    assert!(skip_fused_if_end(
        &mut st, &mut hits, &mut extra, before, 11
    ));
    assert_eq!((hits.total, hits.by_opcode[11], extra), (2, 2, Some(1)));
}

#[test]
fn lowered_expressions_preserve_bounds_and_argument_types() {
    let mut store = yu_vm::value::VariableStore::new();
    let mut st = ExecState::new(0, 0);
    let [idx, x, lo, hi] = [1400, 1401, 1402, 1403].map(|id| VarRef::new(VarSpace::At, id));
    store.reset_scalar_int(idx, 1);
    store.reset_scalar_int(x, 9);
    store.declare(lo, ElemType::Int, &[2], &Value::Int(5));
    store.declare(hi, ElemType::Int, &[2], &Value::Int(9));
    let range = [
        LoadVar(idx),
        LoadArr1(lo),
        LoadVar(x),
        Bin(0x53),
        LoadVar(idx),
        LoadArr1(hi),
        LoadVar(x),
        Bin(0x5a),
        Bin(0x26),
    ];
    let check = DirectExpr::lower(&range).unwrap();
    assert_eq!(check.eval(&store, &st), Some(1));
    store.reset_scalar_int(x, 10);
    assert_eq!(check.eval(&store, &st), Some(0));
    store.reset_scalar_int(idx, -1);
    assert_eq!(check.eval(&store, &st), None);
    let arg = DirectExpr::lower(&[ConstI32(1), LoadPint]).unwrap();
    assert_eq!(arg.eval(&store, &st), Some(0));
    st.frames[0].args[0] = Some(Value::Int(42));
    assert_eq!(arg.eval(&store, &st), Some(42));
    st.frames[0].args[0] = Some(Value::Float(42.0));
    assert_eq!(arg.eval(&store, &st), None);
    assert!(DirectExpr::lower(&[ConstI32(17), LoadPint]).is_none());
    assert!(DirectExpr::lower(&[LoadVar(x), LoadSys(1), Bin(0x2b)]).is_none());
}

#[test]
fn direct_filters_check_both_operands_and_match_indices() {
    let [i, tags, values, a, b] =
        [1400, 1401, 1402, 1403, 1404].map(|id| VarRef::new(VarSpace::At, id));
    let mut store = yu_vm::value::VariableStore::new();
    let st = ExecState::new(0, 0);
    let mut code = [
        LoadVar(i),
        LoadArr1(tags),
        ConstI32(3),
        Bin(0x3d),
        LoadVar(i),
        LoadArr1(values),
        LoadVar(a),
        Bin(0x3d),
        LoadVar(i),
        LoadArr1(values),
        LoadVar(b),
        Bin(0x3d),
        Bin(0x7c),
        Bin(0x26),
    ];
    let filter = DirectExpr::lower(&code).unwrap();
    store.reset_scalar_int(i, 0);
    store.reset_scalar_int(a, 1);
    store.declare(tags, ElemType::Int, &[1], &Value::Int(3));
    store.declare(values, ElemType::Int, &[1], &Value::Int(1));
    assert_eq!(filter.eval(&store, &st), None);
    store.reset_scalar_int(b, 2);
    assert_eq!(filter.eval(&store, &st), Some(1));
    store.reset_scalar_int(a, 3);
    assert_eq!(filter.eval(&store, &st), Some(0));
    code[8] = LoadLc;
    assert!(DirectExpr::lower(&code).is_none());
}

#[test]
fn numbered_layers_require_matching_counters_and_only_one_write() {
    let mut builder = ScriptBuilder::new();
    let array = VarRef::new(VarSpace::Dollar, 1200);
    let lc = ExprRef::Code { start: 0, len: 1 };
    builder.exprs.push(ExprOp::LoadLc);
    builder.str_parts.extend([
        StrPart::Lit(0),
        StrPart::Arr1(array, lc),
        StrPart::Int(ExprRef::Const(1)),
    ]);
    builder.cg_args.push(CgArg {
        slot: 39,
        comp: 0,
        expr: CallArgExpr::Int(lc),
    });
    let mut ops = [
        Op {
            opcode: 1,
            plan: Plan::Loop {
                limit: ExprRef::Const(2),
                end_pc: 2,
            },
        },
        Op {
            opcode: 2,
            plan: Plan::Cg {
                id_start: 0,
                id_len: 3,
                idno_start: 0,
                idno_len: 0,
                args_start: 0,
                args_len: 1,
                file_slot: u8::MAX,
            },
        },
        Op {
            opcode: 3,
            plan: Plan::LoopEnd,
        },
    ];
    assert!(numbered_layers(&ops, &builder, 0).is_some());
    builder.cg_args[0].comp = 1;
    assert!(numbered_layers(&ops, &builder, 0).is_none());
    builder.cg_args[0].comp = 0;
    builder.exprs[0] = ExprOp::LoadMouseX;
    assert!(numbered_layers(&ops, &builder, 0).is_none());
    builder.exprs[0] = ExprOp::LoadLc;
    ops[2] = Op::GENERIC;
    assert!(numbered_layers(&ops, &builder, 0).is_none());
}

#[test]
fn bytecode_types_stay_compact() {
    assert!(std::mem::size_of::<ExprOp>() <= 8);
    assert!(std::mem::size_of::<ExprRef>() <= 8);
    assert!(std::mem::size_of::<Op>() <= 24);
}
