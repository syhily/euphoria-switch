use yu_model::value::ElemType;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_model::value::VariableStore;

#[test]
fn array_str_2d_reads_expected_cells_and_rejects_out_of_bounds() {
    let mut store = VariableStore::new();
    let r = VarRef::new(VarSpace::Dollar, 3100);
    store.declare(r, ElemType::Str, &[3, 4], &Value::Str(Vec::new()));
    for i0 in 0..3i64 {
        for i1 in 0..4i64 {
            let bytes = format!("{i0}:{i1}").into_bytes();
            store
                .write_array_str(r, &[i0, i1], &bytes)
                .expect("in-bounds cell write");
        }
    }

    for i0 in 0..3i64 {
        for i1 in 0..4i64 {
            let expected = format!("{i0}:{i1}").into_bytes();
            assert_eq!(store.array_str_2d(r, i0, i1), Some(expected.as_slice()));
        }
    }

    assert_eq!(store.array_str_2d(r, -1, 0), None);
    assert_eq!(store.array_str_2d(r, 0, -1), None);
    assert_eq!(store.array_str_2d(r, 3, 0), None);
    assert_eq!(store.array_str_2d(r, 0, 4), None);
    assert_eq!(store.array_str_2d(VarRef::new(VarSpace::Dollar, 3101), 0, 0), None);

    store.write_array_str(r, &[2, 3], b"").expect("clear last cell");
    assert_eq!(store.array_str_2d(r, 2, 3), Some([].as_slice()));

    let int_arr = VarRef::new(VarSpace::At, 3102);
    store.declare(int_arr, ElemType::Int, &[2, 2], &Value::Int(0));
    assert_eq!(store.array_str_2d(int_arr, 0, 0), None);

    let str_1d = VarRef::new(VarSpace::Dollar, 3103);
    store.declare(str_1d, ElemType::Str, &[4], &Value::Str(b"x".to_vec()));
    assert_eq!(store.array_str_2d(str_1d, 0, 0), None);
}
