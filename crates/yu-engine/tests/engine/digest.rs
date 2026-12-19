use yu_engine::engine::vm_store_text;
use yu_model::value::ElemType;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_model::value::VariableStore;

#[test]
fn store_text_lists_ints_and_floats_before_strings_by_slot() {
    let mut store = VariableStore::new();
    store.declare(
        VarRef::new(VarSpace::Dollar, 7),
        ElemType::Str,
        &[],
        &Value::Str(b"ab".to_vec()),
    );
    store.declare(VarRef::new(VarSpace::At, 12), ElemType::Int, &[2, 3], &Value::Int(5));
    store.declare(VarRef::new(VarSpace::At, 3), ElemType::Float, &[], &Value::Float(1.0));
    assert_eq!(
        vm_store_text(&store),
        "3\tF\t\t1\t3ff0000000000000\n12\tI\t2x3x\t6\t5 5 5 5 5 5\n7\tS\t\t1\t6162\n"
    );
}
