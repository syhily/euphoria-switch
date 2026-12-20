use yu_model::code;
use yu_model::value::ElemType;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_model::value::VariableStore;
use yu_model::value::int_compound_op;
use yu_model::value::linear_offset;
use yu_model::value::linear_offset_prefix_for;
use yu_test_support::evidence;

#[test]
fn store_fingerprint_is_order_independent_and_value_sensitive() {
    let mut first = VariableStore::new();
    first.declare(VarRef::new(VarSpace::At, 7), ElemType::Int, &[2], &Value::Int(3));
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
    second.declare(VarRef::new(VarSpace::At, 7), ElemType::Int, &[2], &Value::Int(3));
    assert_eq!(first.store_fingerprint(), second.store_fingerprint());
    assert!(first.write_scalar_str(VarRef::new(VarSpace::Dollar, 9), b"y"));
    assert_ne!(first.store_fingerprint(), second.store_fingerprint());
}

#[test]
fn cast_empty_string_to_int_is_zero() {
    assert_eq!(Value::Str(Vec::new()).cast_to_int().unwrap(), Value::Int(0));
    assert_eq!(Value::Str(b"  ".to_vec()).cast_to_int().unwrap(), Value::Int(0));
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
    assert_eq!(get(&game, "varinfo.strtype.empty.errors"), "[[\"0x45cb10\",101450]]");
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
    assert_eq!(ints(&store, r, dims[0] as usize), values(&format!("{grow}.values")));
    let shrink = "varact_arrays.dimsize_shrink_to_3";
    let dims = values(&format!("{shrink}.dims"));
    store.resize_1d(r, dims[0] as usize).unwrap();
    assert_eq!(ints(&store, r, dims[0] as usize), values(&format!("{shrink}.values")));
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
        for (i, v) in [b"aa".to_vec(), b"bb".to_vec(), b"cc".to_vec()].into_iter().enumerate() {
            store.write(s, &[i as i64], &Value::Str(v)).unwrap();
        }
        store.shift_1d(s, 0, push).unwrap();
        let raw = get(&format!("varact_arrays.{key}.values"));
        let want: Vec<Vec<u8>> = raw
            .trim_matches(|c| c == '[' || c == ']')
            .split(',')
            .map(|cell| cell.trim().trim_matches('"').chars().map(|c| c as u8).collect())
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
    assert_eq!(linear_offset_prefix_for(None, &dims, &[129, 0]).unwrap(), 129 * 256);
    assert_eq!(linear_offset_prefix_for(None, &dims, &[1, 2]).unwrap(), 256 + 2);
    assert!(linear_offset_prefix_for(None, &dims, &[256]).is_err());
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
    assert_eq!(Value::Float(5.0).div(&Value::Float(0.0)).unwrap(), Value::Float(5.0));
    assert_eq!(Value::Float(-5.0).div(&Value::Float(0.0)).unwrap(), Value::Float(-5.0));
    assert_eq!(Value::Float(0.0).div(&Value::Float(0.0)).unwrap(), Value::Float(0.0));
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
    assert_eq!(Value::Int(123).cast_to_str().unwrap(), Value::Str(b"123".to_vec()));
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
fn incremental_fingerprint_matches_uncached_across_mutations() -> Result<(), yu_diag::Diag> {
    let mut store = VariableStore::new();
    let vars = [
        VarRef::new(VarSpace::At, 1000),
        VarRef::new(VarSpace::Dollar, 1000),
        VarRef::new(VarSpace::At, 1421),
        VarRef::new(VarSpace::Dollar, 1421),
    ];
    store.enable_fingerprint_cache();
    for step in 0..32u32 {
        for (i, &r) in vars.iter().enumerate() {
            if step % 3 == 0 {
                store.declare(r, ElemType::Int, &[], &Value::Int(i64::from(step) + i as i64));
            } else if step % 3 == 1 {
                let _ = store.write(r, &[], &Value::Int(i64::from(step) * 7));
            } else if i % 2 == 1 {
                let _ = store.write(r, &[], &Value::Str(format!("s{step}").into_bytes()));
            }
        }
        assert_eq!(
            store.store_fingerprint_cached(),
            store.store_fingerprint(),
            "step {step}"
        );
    }
    let plain_fp = store.store_fingerprint();
    assert_eq!(store.store_fingerprint_cached_excluding(&[9999]), plain_fp);
    store.remove(vars[0]);
    store.remove(vars[1]);
    assert_eq!(store.store_fingerprint_cached(), store.store_fingerprint());

    let mut arr_store = VariableStore::new();
    let a0 = VarRef::new(VarSpace::At, 2000);
    let a1 = VarRef::new(VarSpace::At, 2001);
    let a2 = VarRef::new(VarSpace::At, 2002);
    arr_store.declare(a0, ElemType::Int, &[4, 4], &Value::Int(3));
    arr_store.declare(a1, ElemType::Int, &[4, 4], &Value::Int(5));
    arr_store.declare(a2, ElemType::Int, &[16], &Value::Int(7));
    arr_store.enable_fingerprint_cache();
    assert_eq!(arr_store.store_fingerprint_cached(), arr_store.store_fingerprint());
    for step in 0..16u32 {
        arr_store.transfer_row(a0, step as usize % 3, a1, (step as usize + 1) % 3, 3);
        arr_store.fill_1d_int(a2, 1, 4, i64::from(step));
        arr_store.copy_int_rows(&[a1], step as usize % 3, (step as usize + 1) % 3, a2, 1, 2);
        assert_eq!(
            arr_store.store_fingerprint_cached(),
            arr_store.store_fingerprint(),
            "array step {step}"
        );
    }
    Ok(())
}
