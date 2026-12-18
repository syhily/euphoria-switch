use yu_model::code;
use yu_model::value::*;
use yu_test_support::{evidence, repo_str};

#[test]
fn store_fingerprint_is_order_independent_and_value_sensitive() {
    let mut first = VariableStore::new();
    first.declare(
        VarRef::new(VarSpace::At, 7),
        ElemType::Int,
        &[2],
        &Value::Int(3),
    );
    first.declare(
        VarRef::new(VarSpace::Dollar, 9),
        ElemType::Str,
        &[],
        &Value::Str(b"x".to_vec()),
    );
    let mut second = VariableStore::new();
    second.declare(
        VarRef::new(VarSpace::Dollar, 9),
        ElemType::Str,
        &[],
        &Value::Str(b"x".to_vec()),
    );
    second.declare(
        VarRef::new(VarSpace::At, 7),
        ElemType::Int,
        &[2],
        &Value::Int(3),
    );
    assert_eq!(first.store_fingerprint(), second.store_fingerprint());
    assert!(first.write_scalar_str(VarRef::new(VarSpace::Dollar, 9), b"y"));
    assert_ne!(first.store_fingerprint(), second.store_fingerprint());
}

#[test]
fn cast_empty_string_to_int_is_zero() {
    assert_eq!(Value::Str(Vec::new()).cast_to_int().unwrap(), Value::Int(0));
    assert_eq!(
        Value::Str(b"  ".to_vec()).cast_to_int().unwrap(),
        Value::Int(0)
    );
}

fn ints(store: &VariableStore, r: VarRef, n: usize) -> Vec<i64> {
    (0..n)
        .map(|i| store.read(r, &[i as i64]).unwrap().as_int().unwrap())
        .collect()
}

fn strs(store: &VariableStore, r: VarRef, n: usize) -> Vec<Vec<u8>> {
    (0..n)
        .map(|i| match store.read(r, &[i as i64]).unwrap() {
            Value::Str(b) => b,
            _ => Vec::new(),
        })
        .collect()
}

#[test]
fn var_save_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;
    let sdk = evidence!("p1_var_save_vectors.flat.tsv");
    let game = evidence!("p1_var_save_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    assert_eq!(
        get(&game, "varinfo.strtype.empty.errors"),
        "[[\"0x45cb10\",101450]]"
    );
    let diff = evidence!("p1_var_save_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(get(&check, "error_reporters.0x45cb10.game"), "\"0x45eef0\"");
    assert_eq!(get(&diff, "twins.varact"), get(&check, "handlers.84.game"));
    assert_eq!(get(&diff, "twins.varinfo"), get(&check, "handlers.85.game"));
    assert_eq!(
        get(&diff, "twins.save_serializer"),
        get(&check, "paired.save_serializer.game")
    );
}

#[test]
fn dimsize_grow_zero_fills_and_shrink_truncates_per_0474() {
    let evidence = evidence!("p1_var_save_vectors.flat.tsv");
    let get = |path: &str| yu_test_support::evidence::get(&evidence, path);
    let values = |path: &str| -> Vec<i64> { yu_test_support::evidence::ints(get(path)) };
    let mut store = VariableStore::new();
    let r = VarRef::new(VarSpace::At, 1003);
    store.declare(r, ElemType::Int, &[4], &Value::Int(0));
    for (i, v) in [10, 20, 30, 40].into_iter().enumerate() {
        store.write(r, &[i as i64], &Value::Int(v)).unwrap();
    }
    let grow = "varact_arrays.dimsize_grow_4_to_6";
    let dims = values(&format!("{grow}.dims"));
    store.resize_1d(r, dims[0] as usize).unwrap();
    assert_eq!(
        ints(&store, r, dims[0] as usize),
        values(&format!("{grow}.values"))
    );
    let shrink = "varact_arrays.dimsize_shrink_to_3";
    let dims = values(&format!("{shrink}.dims"));
    store.resize_1d(r, dims[0] as usize).unwrap();
    assert_eq!(
        ints(&store, r, dims[0] as usize),
        values(&format!("{shrink}.values"))
    );
    assert!(store.read(r, &[dims[0]]).is_err());
}

#[test]
fn push_pop_shift_and_zero_the_endpoint_per_0474() {
    let evidence = evidence!("p1_var_save_vectors.flat.tsv");
    let get = |path: &str| yu_test_support::evidence::get(&evidence, path).to_string();
    let mut store = VariableStore::new();
    let r = VarRef::new(VarSpace::At, 1004);
    for (key, push) in [("push_int_pos1", true), ("pop_int_pos1", false)] {
        store.declare(r, ElemType::Int, &[4], &Value::Int(0));
        for (i, v) in [10, 20, 30, 40].into_iter().enumerate() {
            store.write(r, &[i as i64], &Value::Int(v)).unwrap();
        }
        store.shift_1d(r, 1, push).unwrap();
        assert_eq!(
            ints(&store, r, 4),
            yu_test_support::evidence::ints(&get(&format!("varact_arrays.{key}.state.values"))),
            "{key}"
        );
    }
    let s = VarRef::new(VarSpace::Dollar, 1005);
    for (key, push) in [("push_str_pos0", true), ("pop_str_pos0", false)] {
        store.declare(s, ElemType::Str, &[3], &Value::Str(Vec::new()));
        for (i, v) in [b"aa".to_vec(), b"bb".to_vec(), b"cc".to_vec()]
            .into_iter()
            .enumerate()
        {
            store.write(s, &[i as i64], &Value::Str(v)).unwrap();
        }
        store.shift_1d(s, 0, push).unwrap();
        let raw = get(&format!("varact_arrays.{key}.values"));
        let want: Vec<Vec<u8>> = raw
            .trim_matches(|c| c == '[' || c == ']')
            .split(',')
            .map(|cell| {
                cell.trim()
                    .trim_matches('"')
                    .chars()
                    .map(|c| c as u8)
                    .collect()
            })
            .collect();
        assert_eq!(strs(&store, s, 3), want, "{key}");
    }
}

#[test]
fn string_ordering_uses_official_numeric_zero() {
    let name = Value::Str(b"\x83\x6c\x83\x93".to_vec());
    assert!(name.lt(&Value::Int(8192)).unwrap());
    assert!(!name.gt(&Value::Int(8192)).unwrap());
    assert!(name.le(&Value::Int(8192)).unwrap());
    assert!(!name.ge(&Value::Int(8192)).unwrap());

    assert!(Value::Int(8192).gt(&name).unwrap());

    let other = Value::Str(b"abc".to_vec());
    assert!(!name.lt(&other).unwrap());
    assert!(name.le(&other).unwrap());
    assert!(name.ge(&other).unwrap());
}

#[test]
fn row_major_last_dim_fastest() {
    let dims = [2, 3];
    assert_eq!(linear_offset(&dims, &[0, 0]).unwrap(), 0);
    assert_eq!(linear_offset(&dims, &[0, 2]).unwrap(), 2);
    assert_eq!(linear_offset(&dims, &[1, 0]).unwrap(), 3);
    assert_eq!(linear_offset(&dims, &[1, 2]).unwrap(), 5);
}

#[test]
fn prefix_index_uses_provided_rank() {
    let dims = [256, 256];
    assert_eq!(linear_offset_prefix_for(None, &dims, &[129]).unwrap(), 129);
    assert_eq!(
        linear_offset_prefix_for(None, &dims, &[129, 0]).unwrap(),
        129 * 256
    );
    assert_eq!(
        linear_offset_prefix_for(None, &dims, &[1, 2]).unwrap(),
        256 + 2
    );
    assert!(linear_offset_prefix_for(None, &dims, &[256]).is_err());
}

#[test]
fn partial_index_store_is_opt_in() {
    let mut store = VariableStore::new();
    let r = VarRef::new(VarSpace::At, 1177);
    store.declare(r, ElemType::Int, &[256, 256], &Value::Int(0));

    assert!(store.write(r, &[129], &Value::Int(2)).is_err());
    store.partial_index = true;
    store.write(r, &[129], &Value::Int(2)).unwrap();
    assert_eq!(store.read(r, &[129]).unwrap(), Value::Int(2));
    assert_eq!(store.read(r, &[129, 0]).unwrap(), Value::Int(0));
    assert_eq!(store.read(r, &[0, 129]).unwrap(), Value::Int(2));
}

#[test]
fn array_write_fills_scalar_and_reads_zero_element() {
    let mut store = VariableStore::new();
    let r = VarRef::new(VarSpace::At, 1000);
    store.declare(r, ElemType::Int, &[10], &Value::Int(0));
    store.write(r, &[3], &Value::Int(7)).unwrap();

    assert_eq!(store.read(r, &[]).unwrap(), Value::Int(0));
    assert_eq!(store.read(r, &[3]).unwrap(), Value::Int(7));
}

#[test]
fn out_of_range_is_fatal() {
    let mut store = VariableStore::new();
    let r = VarRef::new(VarSpace::At, 1001);
    store.declare(r, ElemType::Int, &[2, 2], &Value::Int(0));
    let d = store.write(r, &[2, 0], &Value::Int(1)).unwrap_err();
    assert_eq!(d.code.as_ref(), code::rt::VAR_SHAPE);
}

#[test]
fn negative_index_is_official_bounds_error() {
    let mut store = VariableStore::new();
    let r = VarRef::new(VarSpace::At, 1002);
    store.declare(r, ElemType::Int, &[50], &Value::Int(0));
    let d = store.read(r, &[-1]).unwrap_err();
    assert_eq!(d.code.as_ref(), code::rt::VAR_SHAPE);
    assert_eq!(d.severity, yu_diag::Severity::Recoverable);
    assert!(d.detail.contains("0x1a202"), "{d:?}");

    let d = linear_offset_prefix_for(None, &[50], &[-1]).unwrap_err();
    assert_eq!(d.severity, yu_diag::Severity::Recoverable);
}

#[test]
fn float_div_zero_keeps_dividend() {
    assert_eq!(
        Value::Float(5.0).div(&Value::Float(0.0)).unwrap(),
        Value::Float(5.0)
    );
    assert_eq!(
        Value::Float(-5.0).div(&Value::Float(0.0)).unwrap(),
        Value::Float(-5.0)
    );
    assert_eq!(
        Value::Float(0.0).div(&Value::Float(0.0)).unwrap(),
        Value::Float(0.0)
    );
}

#[test]
fn string_concat_and_int_div_zero() {
    let a = Value::Str(b"ABC".to_vec());
    let b = Value::Str(b".BMP".to_vec());
    assert_eq!(a.add(&b).unwrap(), Value::Str(b"ABC.BMP".to_vec()));

    assert_eq!(Value::Int(1).div(&Value::Int(0)).unwrap(), Value::Int(0));
    assert_eq!(Value::Int(7).rem(&Value::Int(0)).unwrap(), Value::Int(0));
}

#[test]
fn float_to_string_is_six_decimals() {
    assert_eq!(
        Value::Float(1.5).cast_to_str().unwrap(),
        Value::Str(b"1.500000".to_vec())
    );
    assert_eq!(
        Value::Int(123).cast_to_str().unwrap(),
        Value::Str(b"123".to_vec())
    );
}

#[test]
fn int_compound_div_and_rem_by_zero_keep_the_value() {
    assert_eq!(int_compound_op(4, 100, 0), Some(100));
    assert_eq!(int_compound_op(5, 100, 0), Some(100));
    assert_eq!(int_compound_op(4, 100, 7), Some(14));
    assert_eq!(int_compound_op(5, -7, 2), Some(-1));
    assert_eq!(int_compound_op(5, i64::MIN, -1), Some(0));
}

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

    assert_eq!(
        Value::Float(9_223_372_036_854_775_808.0).to_int_lossy(),
        i64::MIN
    );
    assert_eq!(
        Value::Float(-9_223_372_036_854_775_808.0).to_int_lossy(),
        i64::MIN
    );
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
    store
        .write_owned(s, &[3], Value::Str(b"replaced".to_vec()))
        .unwrap();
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
    assert_eq!(
        store.scalar_int(a),
        Some(15),
        "0x41f90c: /= 0 writes nothing"
    );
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
    store.declare(
        strings,
        ElemType::Str,
        &[2, 2],
        &Value::Str(b"init".to_vec()),
    );
    assert!(matches!(
        store.slot(scalar).unwrap().storage,
        SlotData::ScalarInt(4)
    ));

    let restored = vec![Value::Int(8), Value::Int(13), Value::Int(21)];
    store.restore_elements(ints, restored.clone()).unwrap();
    assert_eq!(store.slot(ints).unwrap().to_values(), restored);
    store.reset_declared(ints, ElemType::Int, &[3], &Value::Int(5));
    assert_eq!(
        store.slot(ints).unwrap().to_values(),
        vec![Value::Int(5); 3]
    );

    store
        .write(strings, &[1, 0], &Value::Str(b"borrowed".to_vec()))
        .unwrap();
    assert_eq!(
        store.read_str(strings, &[]).unwrap(),
        Some(b"init".as_slice())
    );
    assert_eq!(
        store.read_str(strings, &[1, 0]).unwrap(),
        Some(b"borrowed".as_slice())
    );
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
    assert_eq!(
        store.read_str(strings, &[1, 1]).unwrap(),
        Some(b"d".as_slice())
    );

    store
        .restore_elements(floats, vec![Value::Float(1.25), Value::Float(2.5)])
        .unwrap();
    assert_eq!(
        store.slot(floats).unwrap().first_value(),
        Some(Value::Float(1.25))
    );
}

#[test]
fn redeclaration_rewrites_type_clears_dims_and_applies_set_per_the_handlers() {
    use yu_test_support::evidence::{get, int, rows};
    let cases = [
        (
            repo_str!("/reverse/evidence/p0_redeclare_vectors.flat.tsv"),
            None,
        ),
        (
            repo_str!("/reverse/evidence/p0_redeclare_vectors_game.flat.tsv"),
            Some(repo_str!(
                "/reverse/evidence/p0_redeclare_vectors_game_diff.flat.tsv"
            )),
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
            assert_eq!(
                int(get(&evidence, &format!("{base}.after.dim_count"))),
                0,
                "{name}"
            );
            assert_eq!(
                int(get(&evidence, &format!("{base}.after.count"))),
                1,
                "{name}"
            );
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
        (
            VarSpace::At,
            ElemType::Float,
            Value::Float(0.0),
            Value::Float(0.25),
        ),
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

#[cfg(yu_aot)]
#[test]
fn skipped_counter_matches_sequential_writes_and_generation() {
    let mut store = VariableStore::new();
    let counter = VarRef::new(VarSpace::At, 7);
    store.reset_scalar_int(counter, 99);
    let before = store.generation();
    assert!(!store.write_skipped_counter(counter, 0));
    assert_eq!(store.scalar_int(counter), Some(99));
    assert!(store.write_skipped_counter(counter, 76));
    assert_eq!(store.scalar_int(counter), Some(76));
    assert_eq!(store.generation(), before + 76);
    store.declare(counter, ElemType::Int, &[2], &Value::Int(5));
    let before = store.generation();
    assert!(!store.write_skipped_counter(counter, 76));
    assert_eq!(store.generation(), before);
    assert_eq!(store.array_int_1d(counter, 1), Some(5));
}

#[cfg(yu_aot)]
#[test]
fn clear_rows_checks_all_shapes_before_writing_and_preserves_padding() {
    let mut store = VariableStore::new();
    let ids = [1, 2, 3, 4];
    let row = VarRef::new(VarSpace::At, 1);
    let flags = VarRef::new(VarSpace::At, 2);
    let ints = VarRef::new(VarSpace::At, 3);
    let strs = VarRef::new(VarSpace::Dollar, 4);
    store.declare(row, ElemType::Int, &[], &Value::Int(9));
    store.declare(flags, ElemType::Int, &[4], &Value::Int(9));
    store.declare(ints, ElemType::Int, &[4, 5], &Value::Int(9));
    store.declare(strs, ElemType::Str, &[3, 4], &Value::Str(vec![1]));
    let before = store.generation();
    assert!(!store.clear_rows(ids, 4, 2));
    assert!(!store.clear_rows(ids, 2, 4));
    assert!(!store.clear_rows([1, 2, 2, 4], 2, 2));
    assert_eq!(store.generation(), before);
    assert_eq!(store.scalar_int(row), Some(9));
    assert!(store.clear_rows(ids, 2, 2));
    assert_eq!(store.generation(), before + 8);
    assert_eq!(store.scalar_int(row), Some(2));
    for i in 0..3 {
        assert_eq!(
            store.array_int_1d(flags, i),
            Some(if i < 2 { 0 } else { 9 })
        );
        for j in 0..4 {
            let reset = i < 2 && (1..=2).contains(&j);
            assert_eq!(
                store.read(ints, &[i, j]).unwrap(),
                Value::Int(if reset { 0 } else { 9 })
            );
            assert_eq!(
                store.read(strs, &[i, j]).unwrap(),
                Value::Str(if reset { vec![] } else { vec![1] })
            );
        }
    }
}

#[cfg(yu_aot)]
#[test]
fn descending_rows_match_nested_copy_and_preserve_unselected_columns() {
    let mut store = VariableStore::new();
    let [src, dst, col, a, b] =
        [1300, 1301, 1302, 1303, 1304].map(|i| VarRef::new(VarSpace::At, i));
    for id in [src, dst, col] {
        store.declare(id, ElemType::Int, &[], &Value::Int(-1));
    }
    for (id, width) in [(a, 3), (b, 5)] {
        store.declare(id, ElemType::Int, &[6, width], &Value::Int(-1));
        for i in 0..6 {
            store.fill_2d_row_int(id, i, 0, width, i as i64);
        }
    }
    let before = store.generation();
    let vars = [src, dst, col];
    assert!(!store.move_rows_down(&[b, a], vars, 4, 3, 1, 3));
    assert!(!store.move_rows_down(&[a, b], vars, 5, 3, 0, 3));
    assert!(!store.move_rows_down(&[a, b], vars, 1, 3, 0, 3));
    assert_eq!(store.generation(), before);
    assert!(store.move_rows_down(&[a, b], vars, 4, 3, 0, 3));
    assert_eq!(store.generation() - before, 3 * (2 + 3 * 3));
    assert_eq!(
        vars.map(|v| store.scalar_int(v)),
        [Some(2), Some(3), Some(2)]
    );
    for i in 0..6 {
        for j in 0..3 {
            for var in [a, b] {
                assert_eq!(
                    store.array_int_2d(var, i, j),
                    Some(if i >= 3 { i - 1 } else { i })
                );
            }
        }
        assert_eq!(store.array_int_2d(b, i, 3), Some(i));
        assert_eq!(store.array_int_2d(b, i, 4), Some(i));
    }
}

#[cfg(yu_aot)]
#[test]
fn row_transfer_checks_both_shapes_and_skips_column_zero() {
    let mut store = VariableStore::new();
    for (space, ty, value, blank) in [
        (VarSpace::At, ElemType::Int, Value::Int(42), Value::Int(0)),
        (
            VarSpace::Dollar,
            ElemType::Str,
            Value::Str(b"ab".to_vec()),
            Value::Str(vec![]),
        ),
    ] {
        let src = VarRef::new(space, 1300);
        let dst = VarRef::new(space, 1301);
        store.declare(src, ty, &[2, 9], &value);
        store.declare(dst, ty, &[1, 10], &blank);
        let before = store.generation();
        assert!(!store.transfer_row(src, 1, dst, 0, 9));
        assert!(!store.transfer_row(src, 2, dst, 0, 8));
        assert!(!store.transfer_row(src, 1, dst, 1, 8));
        assert_eq!(store.generation(), before);
        assert!(store.transfer_row(src, 1, dst, 0, 8));
        assert_eq!(store.generation(), before + 8);
        for i in 0..10 {
            let expected = if (1..=8).contains(&i) { &value } else { &blank };
            assert_eq!(&store.read(dst, &[0, i]).unwrap(), expected);
        }
    }
}

#[cfg(yu_aot)]
#[test]
fn row_window_stops_at_row_end_and_rechecks_storage_after_restore() {
    let mut store = VariableStore::new();
    let r = VarRef::new(VarSpace::At, 1300);
    store.declare(r, ElemType::Int, &[2, 3], &Value::Int(0));
    store
        .restore_elements(r, (1..=6).map(Value::Int).collect())
        .unwrap();
    let generation = store.generation();
    assert_eq!(store.int_row_window::<3>(r, 0, 1), None);
    assert_eq!(store.int_row_window::<2>(r, 0, 1), Some([2, 3]));
    assert_eq!(store.int_row_window::<3>(r, 1, 0), Some([4, 5, 6]));
    assert_eq!(store.int_row_window::<3>(r, -1, 0), None);
    assert_eq!(store.int_row_window::<3>(r, 2, 0), None);
    assert_eq!(store.int_row_window::<3>(r, 0, usize::MAX), None);
    assert_eq!(store.generation(), generation);
    store.restore_elements(r, vec![Value::Int(7); 6]).unwrap();
    assert_eq!(store.int_row_window::<2>(r, 1, 2), None);
    assert_eq!(store.int_row_window::<2>(r, 1, 1), Some([7, 7]));
    store.declare(r, ElemType::Int, &[6], &Value::Int(9));
    assert_eq!(store.int_row_window::<2>(r, 0, 0), None);
    store.reset_scalar_int(r, 1);
    assert_eq!(store.int_row_window::<2>(r, 0, 0), None);
}

#[test]
fn bulk_array_fill_respects_bounds_and_invalidates_search_index() {
    let mut store = VariableStore::new();
    let a1 = VarRef::new(VarSpace::At, 1300);
    let a2 = VarRef::new(VarSpace::At, 1301);
    let s2 = VarRef::new(VarSpace::Dollar, 1302);
    store.declare(a1, ElemType::Int, &[20], &Value::Int(7));
    store.declare(a2, ElemType::Int, &[4, 8], &Value::Int(9));
    store.declare(s2, ElemType::Str, &[3, 6], &Value::Str(b"keep".to_vec()));

    for _ in 0..5 {
        assert_eq!(store.search_1d_int(a1, 0, 7), Some(Some(0)));
    }
    assert!(store.fill_1d_int(a1, 1, 18, 0));
    assert_eq!(store.array_int_1d(a1, 0), Some(7));
    assert_eq!(store.array_int_1d(a1, 1), Some(0));
    assert_eq!(store.array_int_1d(a1, 18), Some(0));
    assert_eq!(store.array_int_1d(a1, 19), Some(7));
    assert_eq!(store.search_1d_int(a1, 1, 7), Some(Some(19)));
    assert!(!store.fill_1d_int(a1, 15, 6, 0));

    assert!(store.fill_2d_row_int(a2, 2, 1, 6, 0));
    assert_eq!(store.array_int_2d(a2, 2, 0), Some(9));
    assert_eq!(store.array_int_2d(a2, 2, 1), Some(0));
    assert_eq!(store.array_int_2d(a2, 2, 6), Some(0));
    assert_eq!(store.array_int_2d(a2, 2, 7), Some(9));
    assert!(!store.fill_2d_row_int(a2, 4, 0, 1, 0));

    assert!(store.fill_2d_row_str(s2, 1, 1, 4, b""));
    assert_eq!(
        store.read(s2, &[1, 0]).unwrap(),
        Value::Str(b"keep".to_vec())
    );
    assert_eq!(store.read(s2, &[1, 1]).unwrap(), Value::Str(Vec::new()));
    assert_eq!(store.read(s2, &[1, 4]).unwrap(), Value::Str(Vec::new()));
    assert_eq!(
        store.read(s2, &[1, 5]).unwrap(),
        Value::Str(b"keep".to_vec())
    );
}
