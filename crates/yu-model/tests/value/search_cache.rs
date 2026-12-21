use yu_model::value::ElemType;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_model::value::VariableStore;

fn strs(n: usize) -> Vec<Vec<u8>> {
    (0..n).map(|i| format!("key-{i}").into_bytes()).collect()
}

fn assert_matches_linear(store: &VariableStore, r: VarRef, needle: &[u8]) {
    let got = store.search_1d_str(r, 0, needle);
    let slot = store.slot(r).unwrap();
    let yu_model::value::SlotData::Str(values) = &slot.storage else {
        panic!("expected string slot")
    };
    let expected = Some(values.iter().position(|v| v.as_slice() == needle));
    assert_eq!(got, expected, "needle={:?}", String::from_utf8_lossy(needle));
    assert_eq!(
        store.search_1d(r, 0, &Value::Str(needle.to_vec()), ElemType::Str),
        expected.flatten()
    );
}

#[test]
fn cached_str_search_matches_linear_and_survives_unrelated_writes() {
    let mut store = VariableStore::new();
    let r = VarRef::new(VarSpace::Dollar, 10);
    let other = VarRef::new(VarSpace::Dollar, 11);
    let values = strs(401);
    store.declare(r, ElemType::Str, &[401], &Value::Str(Vec::new()));
    for (i, v) in values.iter().enumerate() {
        store.write_array_str(r, &[i as i64], v).unwrap();
    }
    assert_eq!(store.search_1d_str(r, 0, b"key-399"), Some(Some(399)));
    assert_eq!(store.search_1d_str(r, 0, b"missing"), Some(None));
    assert_eq!(store.search_1d_str(r, 400, b"key-0"), Some(None));
    assert_eq!(store.search_1d_str(r, 400, b"key-400"), Some(Some(400)));
    assert_eq!(store.search_1d_str(r, 402, b"key-400"), None);

    store.declare(other, ElemType::Str, &[64], &Value::Str(b"x".to_vec()));
    for round in 0..500 {
        store
            .write_array_str(other, &[(round % 64) as i64], b"other-write")
            .unwrap();
        assert_matches_linear(&store, r, b"key-200");
        assert_matches_linear(&store, r, b"missing");
        assert_eq!(store.search_1d_str(r, 0, b"key-0"), Some(Some(0)));
        assert_eq!(store.search_1d_str(r, 0, b"key-400"), Some(Some(400)));
    }

    store.write_array_str(r, &[399], b"missing").unwrap();
    assert_eq!(store.search_1d_str(r, 0, b"missing"), Some(Some(399)));
    store.write_array_str(r, &[0], b"missing").unwrap();
    assert_eq!(store.search_1d_str(r, 0, b"missing"), Some(Some(0)));
    store.write_array_str(r, &[0], b"key-0").unwrap();
    store.write_array_str(r, &[399], b"key-399").unwrap();
    assert_eq!(store.search_1d_str(r, 0, b"missing"), Some(None));
}

#[test]
fn every_string_array_mutation_invalidates_cached_search() {
    let mut store = VariableStore::new();
    let r = VarRef::new(VarSpace::Dollar, 20);
    store.declare(r, ElemType::Str, &[32], &Value::Str(b"init".to_vec()));
    assert_eq!(store.search_1d_str(r, 0, b"changed"), Some(None));

    store.write(r, &[5], &Value::Str(b"changed".to_vec())).unwrap();
    assert_eq!(store.search_1d_str(r, 0, b"changed"), Some(Some(5)));
    store.write_owned(r, &[5], Value::Str(b"owned".to_vec())).unwrap();
    assert_eq!(store.search_1d_str(r, 0, b"owned"), Some(Some(5)));

    assert!(store.fill_1d_str(r, 10, 3, b"filled"));
    assert_eq!(store.search_1d_str(r, 0, b"filled"), Some(Some(10)));

    store.shift_1d(r, 0, true).unwrap();
    assert_eq!(store.search_1d_str(r, 1, b"filled"), Some(Some(11)));

    assert!(store.resize_1d(r, 64).is_ok());
    assert_eq!(store.search_1d_str(r, 0, b"brand-new"), Some(None));
    assert!(store.resize_1d(r, 32).is_ok());

    store.reset_declared(r, ElemType::Str, &[32], &Value::Str(b"reset".to_vec()));
    assert_eq!(store.search_1d_str(r, 0, b"reset"), Some(Some(0)));

    let data: Vec<Value> = (0..32)
        .map(|i| Value::Str(if i == 17 { b"restored".to_vec() } else { b"z".to_vec() }))
        .collect();
    store.restore_elements(r, data).unwrap();
    assert_eq!(store.search_1d_str(r, 0, b"restored"), Some(Some(17)));
    assert_eq!(store.search_1d_str(r, 0, b"z"), Some(Some(0)));

    assert!(store.remove(r).is_some());
    assert_eq!(store.search_1d_str(r, 0, b"restored"), None);
    store.declare(r, ElemType::Str, &[32], &Value::Str(b"restored".to_vec()));
    assert_eq!(store.search_1d_str(r, 0, b"restored"), Some(Some(0)));
}

#[test]
fn duplicate_needle_returns_first_match_after_cached_negative_or_positive() {
    let mut store = VariableStore::new();
    let r = VarRef::new(VarSpace::Dollar, 30);
    store.declare(r, ElemType::Str, &[64], &Value::Str(Vec::new()));
    store.write_array_str(r, &[9], b"dup").unwrap();
    store.write_array_str(r, &[23], b"dup").unwrap();
    for _ in 0..32 {
        assert_eq!(store.search_1d_str(r, 0, b"dup"), Some(Some(9)));
        assert_eq!(store.search_1d_str(r, 10, b"dup"), Some(Some(23)));
        assert_eq!(store.search_1d_str(r, 24, b"dup"), Some(None));
    }
    store.write_array_str(r, &[9], b"other").unwrap();
    assert_eq!(store.search_1d_str(r, 0, b"dup"), Some(Some(23)));
    store.write_array_str(r, &[23], b"other").unwrap();
    assert_eq!(store.search_1d_str(r, 0, b"dup"), Some(None));
    store.write_array_str(r, &[61], b"dup").unwrap();
    assert_eq!(store.search_1d_str(r, 0, b"dup"), Some(Some(61)));
}

#[test]
fn row_copy_and_clear_operations_write_expected_storage() {
    let mut store = VariableStore::new();
    let src = VarRef::new(VarSpace::Dollar, 40);
    let dst = VarRef::new(VarSpace::Dollar, 41);
    store.declare(src, ElemType::Str, &[4, 4], &Value::Str(Vec::new()));
    store.declare(dst, ElemType::Str, &[4, 4], &Value::Str(Vec::new()));
    for row in 0..4 {
        store.write_array_str(src, &[row, 1], b"needle").unwrap();
    }
    assert!(store.transfer_row(src, 0, dst, 0, 3));
    assert_eq!(store.read(dst, &[0, 1]).unwrap(), Value::Str(b"needle".to_vec()));
    store.write_array_str(src, &[3, 2], b"from-row3").unwrap();
    assert!(store.transfer_row(src, 3, dst, 2, 2));
    assert_eq!(store.read(dst, &[2, 2]).unwrap(), Value::Str(b"from-row3".to_vec()));

    let counter = VarRef::new(VarSpace::At, 60);
    let flags = VarRef::new(VarSpace::At, 61);
    let ints = VarRef::new(VarSpace::At, 62);
    let texts = VarRef::new(VarSpace::Dollar, 63);
    store.declare(counter, ElemType::Int, &[], &Value::Int(0));
    store.declare(flags, ElemType::Int, &[4], &Value::Int(0));
    store.declare(ints, ElemType::Int, &[4, 4], &Value::Int(0));
    store.declare(texts, ElemType::Str, &[4, 4], &Value::Str(Vec::new()));
    assert!(store.transfer_row(src, 0, texts, 0, 3));
    #[cfg(yu_aot)]
    {
        assert!(store.clear_rows([60, 61, 62, 63], 2, 2));
        assert_eq!(store.read(texts, &[0, 1]).unwrap(), Value::Str(Vec::new()));
        store.write_array_str(texts, &[1, 2], b"needle").unwrap();
        assert_eq!(store.read(texts, &[1, 2]).unwrap(), Value::Str(b"needle".to_vec()));
        assert!(store.clear_rows([60, 61, 62, 63], 2, 2));
        assert_eq!(store.read(texts, &[1, 2]).unwrap(), Value::Str(Vec::new()));
    }
}
