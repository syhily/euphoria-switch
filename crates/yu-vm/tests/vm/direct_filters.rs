use yu_model::value::ElemType;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_vm::vm::ExecState;
use yu_vm::vm::plan::CallArgExpr;
use yu_vm::vm::plan::CgArg;
use yu_vm::vm::plan::DirectExpr;
use yu_vm::vm::plan::ExprOp;
use yu_vm::vm::plan::ExprOp::Bin;
use yu_vm::vm::plan::ExprOp::ConstI32;
use yu_vm::vm::plan::ExprOp::LoadArr1;
use yu_vm::vm::plan::ExprOp::LoadLc;
use yu_vm::vm::plan::ExprOp::LoadVar;
use yu_vm::vm::plan::ExprRef;
use yu_vm::vm::plan::Op;
use yu_vm::vm::plan::Plan;
use yu_vm::vm::plan::ScriptBuilder;
use yu_vm::vm::plan::StrPart;
use yu_vm::vm::plan::numbered_layers;

#[test]
fn direct_filters_check_both_operands_and_match_indices() {
    let [i, tags, values, a, b] = [1400, 1401, 1402, 1403, 1404].map(|id| VarRef::new(VarSpace::At, id));
    let mut store = yu_model::value::VariableStore::new();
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
