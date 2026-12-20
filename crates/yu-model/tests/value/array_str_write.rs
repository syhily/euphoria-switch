use yu_model::value::ElemType;
use yu_model::value::SlotData;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_model::value::VariableStore;

#[test]
fn write_array_str_reuses_cell_buffer_and_preserves_fallback_semantics() {
    let mut store = VariableStore::new();
    let arr = VarRef::new(VarSpace::Dollar, 1500);
    store.declare(arr, ElemType::Str, &[4, 5], &Value::Str(b"initial".to_vec()));

    store
        .write_array_str(arr, &[1, 2], b"longer replacement text value")
        .unwrap();
    assert_eq!(
        str_cell(&store, arr, 7),
        Some(b"longer replacement text value".to_vec())
    );

    let grown_ptr = str_ptr(&store, arr, 7);
    store.write_array_str(arr, &[1, 2], b"x").unwrap();
    assert_eq!(str_cell(&store, arr, 7), Some(b"x".to_vec()));
    assert_eq!(
        grown_ptr,
        str_ptr(&store, arr, 7),
        "smaller write must reuse allocation"
    );

    assert!(store.write_array_str(arr, &[0, 0], b"ok").is_ok());
    assert_eq!(str_cell(&store, arr, 0), Some(b"ok".to_vec()));
    assert!(store.write_array_str(arr, &[99, 0], b"bad").is_err());
    assert_eq!(str_cell(&store, arr, 0), Some(b"ok".to_vec()));
}

fn str_ptr(store: &VariableStore, r: VarRef, flat: usize) -> *const u8 {
    match &store.slot(r).unwrap().storage {
        SlotData::Str(values) => values[flat].as_ptr(),
        _ => unreachable!(),
    }
}

fn str_cell(store: &VariableStore, r: VarRef, flat: usize) -> Option<Vec<u8>> {
    let slot = store.slot(r)?;
    match &slot.storage {
        SlotData::Str(values) => values.get(flat).cloned(),
        _ => None,
    }
}
