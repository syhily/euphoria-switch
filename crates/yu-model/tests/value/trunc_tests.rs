use yu_model::value::ElemType;
use yu_model::value::SlotData;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_model::value::VariableStore;
use yu_model::value::trunc_f64_to_i64;
use yu_test_support::repo_str;
#[test]
fn trunc_f64_to_i64_follows_the_x87_integer_indefinite_rule() {
    assert_eq!(trunc_f64_to_i64(1.9), 1);
    assert_eq!(trunc_f64_to_i64(-1.9), -1);
    assert_eq!(trunc_f64_to_i64(9_223_372_036_854_775_808.0), i64::MIN);
    assert_eq!(trunc_f64_to_i64(-9_223_372_036_854_775_808.0), i64::MIN);
    assert_eq!(trunc_f64_to_i64(-9_223_372_036_854_775_809.0e0), i64::MIN);
    assert_eq!(trunc_f64_to_i64(f64::NAN), i64::MIN);
    assert_eq!(trunc_f64_to_i64(f64::INFINITY), i64::MIN);
    assert_eq!(trunc_f64_to_i64(f64::NEG_INFINITY), i64::MIN);
    assert_eq!(Value::Float(2.5e9).to_int_param().unwrap(), 2_500_000_000);
    assert_eq!(Value::Float(f64::NAN).to_int_param().unwrap(), i64::MIN);
}

#[test]
fn to_int_lossy_truncates_float_toward_zero_and_parses_strings() {
    assert_eq!(Value::Float(3.7).to_int_lossy(), 3);
    assert_eq!(Value::Float(-3.7).to_int_lossy(), -3);
    assert_eq!(Value::Float(0.9).to_int_lossy(), 0);
    assert_eq!(Value::Str(b"42".to_vec()).to_int_lossy(), 42);
    assert_eq!(Value::Str(b" 42 ".to_vec()).to_int_lossy(), 42);
    assert_eq!(Value::Str(b"x".to_vec()).to_int_lossy(), 0);
    assert_eq!(Value::Int(-7).to_int_lossy(), -7);

    assert_eq!(Value::Float(9_223_372_036_854_775_808.0).to_int_lossy(), i64::MIN);
    assert_eq!(Value::Float(-9_223_372_036_854_775_808.0).to_int_lossy(), i64::MIN);
    assert_eq!(Value::Float(f64::INFINITY).to_int_lossy(), i64::MIN);
    assert_eq!(Value::Float(f64::NAN).to_int_lossy(), i64::MIN);
}

#[test]
fn search_1d_index_matches_linear_across_duplicates_and_mutations() {
    let mut store = VariableStore::new();
    let s = VarRef::new(VarSpace::Dollar, 1200);
    store.declare(s, ElemType::Str, &[32], &Value::Str(Vec::new()));
    for i in 0..32usize {
        let label = format!("k{}", i % 10);
        store
            .write_owned(s, &[i as i64], Value::Str(label.into_bytes()))
            .unwrap();
    }
    for _ in 0..8 {
        assert_eq!(store.search_1d_str(s, 0, b"k3"), Some(Some(3)));
        assert_eq!(store.search_1d_str(s, 4, b"k3"), Some(Some(13)));
        assert_eq!(store.search_1d_str(s, 24, b"k3"), Some(None));
        assert_eq!(store.search_1d_str(s, 0, b"missing"), Some(None));
    }
    store.write_owned(s, &[3], Value::Str(b"replaced".to_vec())).unwrap();
    assert_eq!(store.search_1d_str(s, 0, b"k3"), Some(Some(13)));
    assert_eq!(store.search_1d_str(s, 0, b"replaced"), Some(Some(3)));
    store.shift_1d(s, 0, true).unwrap();
    assert_eq!(store.search_1d_str(s, 0, b"replaced"), Some(Some(4)));
    store.resize_1d(s, 4).unwrap();
    assert_eq!(store.search_1d_str(s, 0, b"replaced"), Some(None));
}

#[test]
fn fast_typed_writes_preserve_semantics_and_fallback_on_mismatch() {
    let mut store = VariableStore::new();
    let a = VarRef::new(VarSpace::At, 1000);
    let f = VarRef::new(VarSpace::At, 1001);
    let s1 = VarRef::new(VarSpace::Dollar, 1002);
    let s2 = VarRef::new(VarSpace::Dollar, 1003);
    store.declare(a, ElemType::Int, &[], &Value::Int(10));
    store.declare(f, ElemType::Float, &[], &Value::Float(1.5));
    store.declare(s1, ElemType::Str, &[], &Value::Str(b"hello".to_vec()));
    store.declare(s2, ElemType::Str, &[], &Value::Str(b"world".to_vec()));

    assert!(store.write_scalar_int_op(a, 1, 5));
    assert_eq!(store.scalar_int(a), Some(15));
    assert!(store.write_scalar_int_op(a, 4, 0));
    assert_eq!(store.scalar_int(a), Some(15), "0x41f90c: /= 0 writes nothing");
    assert!(!store.write_scalar_int_op(f, 0, 7));
    assert!(store.copy_scalar_str(s1, s2));
    assert_eq!(store.scalar_str(s1), Some(b"world".as_slice()));
    assert!(store.copy_scalar_str(s1, s1));
    assert_eq!(store.scalar_str(s1), Some(b"world".as_slice()));
}

#[test]
fn compact_storage_round_trips_and_borrowed_strings_match_values() {
    let mut store = VariableStore::new();
    let scalar = VarRef::new(VarSpace::At, 1400);
    let ints = VarRef::new(VarSpace::At, 1401);
    let floats = VarRef::new(VarSpace::At, 1402);
    let strings = VarRef::new(VarSpace::Dollar, 1403);
    store.declare(scalar, ElemType::Int, &[], &Value::Int(4));
    store.declare(ints, ElemType::Int, &[3], &Value::Int(0));
    store.declare(floats, ElemType::Float, &[2], &Value::Float(0.0));
    store.declare(strings, ElemType::Str, &[2, 2], &Value::Str(b"init".to_vec()));
    assert!(matches!(store.slot(scalar).unwrap().storage, SlotData::ScalarInt(4)));

    let restored = vec![Value::Int(8), Value::Int(13), Value::Int(21)];
    store.restore_elements(ints, restored.clone()).unwrap();
    assert_eq!(store.slot(ints).unwrap().to_values(), restored);
    store.reset_declared(ints, ElemType::Int, &[3], &Value::Int(5));
    assert_eq!(store.slot(ints).unwrap().to_values(), vec![Value::Int(5); 3]);

    store
        .write(strings, &[1, 0], &Value::Str(b"borrowed".to_vec()))
        .unwrap();
    assert_eq!(store.read_str(strings, &[]).unwrap(), Some(b"init".as_slice()));
    assert_eq!(store.read_str(strings, &[1, 0]).unwrap(), Some(b"borrowed".as_slice()));
    let borrowed = store.read_str(strings, &[1, 0]).unwrap().unwrap();
    let SlotData::Str(stored_strings) = &store.slot(strings).unwrap().storage else {
        panic!("string slot");
    };
    assert_eq!(
        borrowed.as_ptr(),
        stored_strings[2].as_ptr(),
        "read_str must borrow the stored allocation"
    );
    assert_eq!(store.read_str(ints, &[0]).unwrap(), None);
    store
        .restore_elements(
            strings,
            vec![
                Value::Str(b"a".to_vec()),
                Value::Str(b"b".to_vec()),
                Value::Str(b"c".to_vec()),
                Value::Str(b"d".to_vec()),
            ],
        )
        .unwrap();
    assert_eq!(store.read_str(strings, &[1, 1]).unwrap(), Some(b"d".as_slice()));

    store
        .restore_elements(floats, vec![Value::Float(1.25), Value::Float(2.5)])
        .unwrap();
    assert_eq!(store.slot(floats).unwrap().first_value(), Some(Value::Float(1.25)));
}

#[test]
fn redeclaration_rewrites_type_clears_dims_and_applies_set_per_the_handlers() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::rows;
    let cases = [
        (repo_str!("/reverse/evidence/p0_redeclare_vectors.flat.tsv"), None),
        (
            repo_str!("/reverse/evidence/p0_redeclare_vectors_game.flat.tsv"),
            Some(repo_str!("/reverse/evidence/p0_redeclare_vectors_game_diff.flat.tsv")),
        ),
    ];
    for (flat, diff) in cases {
        let evidence = rows(flat);
        if let Some(diff) = diff {
            assert_eq!(get(&rows(diff), "differing_leaves"), "0");
        }
        let mut store = VariableStore::new();
        for (i, (name, elem, init)) in [
            ("int", ElemType::Int, Value::Int(42)),
            ("int_from_str", ElemType::Int, Value::Int(7)),
            ("flt", ElemType::Float, Value::Float(1.5)),
            ("flt_whole", ElemType::Float, Value::Float(3.0)),
            ("str", ElemType::Str, Value::Str(b"hi".to_vec())),
        ]
        .into_iter()
        .enumerate()
        {
            let base = format!("redeclaration.{name}");
            assert_eq!(int(get(&evidence, &format!("{base}.after.dim_count"))), 0, "{name}");
            assert_eq!(int(get(&evidence, &format!("{base}.after.count"))), 1, "{name}");
            let r = VarRef::new(VarSpace::At, 1500 + i as u16);
            store.reset_declared(r, elem, &[], &init);
            let slot = store.slot(r).unwrap();
            assert_eq!(slot.ty, elem, "{name}");
            assert!(slot.dims.is_empty(), "{name}");
            assert_eq!(slot.to_values(), vec![init.clone()], "{name}");
        }
    }
}

#[test]
fn sparse_shifts_match_full_rotations_after_writes_resize_and_restore() {
    let mut store = VariableStore::new();
    for (space, ty, zero, sample) in [
        (VarSpace::At, ElemType::Int, Value::Int(0), Value::Int(7)),
        (
            VarSpace::Dollar,
            ElemType::Str,
            Value::Str(vec![]),
            Value::Str(vec![42]),
        ),
        (VarSpace::At, ElemType::Float, Value::Float(0.0), Value::Float(0.25)),
    ] {
        let var = VarRef::new(space, 1226);
        let mut expected = vec![zero.clone(); 401];
        store.declare(var, ty, &[401], &zero);
        for i in 0..240 {
            if i == 100 {
                expected.resize(89, zero.clone());
                store.resize_1d(var, 89).unwrap();
            }
            let n = expected.len();
            if i == 120 {
                expected[n - 1] = sample.clone();
                store.restore_elements(var, expected.clone()).unwrap();
            }
            if i % 3 == 0 {
                let j = i * 23 % n;
                expected[j] = sample.clone();
                if i % 2 == 0 {
                    store.write(var, &[j as i64], &sample).unwrap();
                } else {
                    store.write_owned(var, &[j as i64], sample.clone()).unwrap();
                }
            }
            let pos = (i * 37 % (n + 10)).min(n - 1);
            let push = i % 4 != 1;
            if push {
                expected[pos..].rotate_right(1);
                expected[pos] = zero.clone();
            } else {
                expected[pos..].rotate_left(1);
                expected[n - 1] = zero.clone();
            }
            let before = store.generation();
            store.shift_1d(var, pos, push).unwrap();
            assert_eq!(store.generation(), before + 1);
            assert_eq!(store.slot(var).unwrap().to_values(), expected);
        }
    }
}
