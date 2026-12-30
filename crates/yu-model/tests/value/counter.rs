use yu_model::value::ElemType;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_model::value::VariableStore;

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
        assert_eq!(store.array_int_1d(flags, i), Some(if i < 2 { 0 } else { 9 }));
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
    let [src, dst, col, a, b] = [1300, 1301, 1302, 1303, 1304].map(|i| VarRef::new(VarSpace::At, i));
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
    assert_eq!(vars.map(|v| store.scalar_int(v)), [Some(2), Some(3), Some(2)]);
    for i in 0..6 {
        for j in 0..3 {
            for var in [a, b] {
                assert_eq!(store.array_int_2d(var, i, j), Some(if i >= 3 { i - 1 } else { i }));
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
    store.restore_elements(r, (1..=6).map(Value::Int).collect()).unwrap();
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
fn bulk_array_fill_respects_bounds_and_keeps_search_consistent() {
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
    assert_eq!(store.read(s2, &[1, 0]).unwrap(), Value::Str(b"keep".to_vec()));
    assert_eq!(store.read(s2, &[1, 1]).unwrap(), Value::Str(Vec::new()));
    assert_eq!(store.read(s2, &[1, 4]).unwrap(), Value::Str(Vec::new()));
    assert_eq!(store.read(s2, &[1, 5]).unwrap(), Value::Str(b"keep".to_vec()));
}

#[test]
fn affine_array_fill_matches_counter_arithmetic_and_rejects_out_of_range_shapes() {
    let mut store = VariableStore::new();
    let a1 = VarRef::new(VarSpace::At, 1300);
    let a2 = VarRef::new(VarSpace::At, 1301);
    let a3 = VarRef::new(VarSpace::At, 1302);
    store.declare(a1, ElemType::Int, &[6], &Value::Int(9));
    store.declare(a2, ElemType::Int, &[3, 6], &Value::Int(9));
    store.declare(a3, ElemType::Int, &[4], &Value::Int(9));

    let before = store.generation();
    assert!(!store.fill_1d_int_affine(a1, 4, 6, 1, 0));
    assert!(!store.fill_1d_int_affine(a1, 0, 7, 1, 0));
    assert!(!store.fill_2d_row_int_affine(a2, 3, 0, 2, 1, 0));
    assert!(!store.fill_2d_row_int_affine(a2, 0, 4, 3, 1, 0));
    assert_eq!(store.generation(), before);

    assert!(store.fill_1d_int_affine(a1, 2, 4, 3, -2));
    assert!(store.fill_2d_row_int_affine(a2, 2, 2, 3, -1, 0));
    assert!(store.fill_1d_int_affine(a3, 1, 3, i64::MAX, 0));
    assert!(store.generation() > before);
    assert_eq!(store.array_int_1d(a1, 1), Some(9));
    for (position, counter) in [(2, 1), (3, 2), (4, 3), (5, 4)] {
        assert_eq!(store.array_int_1d(a1, position), Some(3 * counter - 2));
    }
    for (position, expected) in [(1, 9), (2, -1), (3, -2), (4, -3), (5, 9)] {
        assert_eq!(store.array_int_2d(a2, 2, position), Some(expected));
    }
    assert_eq!(store.array_int_2d(a2, 1, 2), Some(9));
    assert_eq!(store.array_int_1d(a3, 1), Some(i64::MAX));
    assert_eq!(store.array_int_1d(a3, 2), Some(i64::MAX.wrapping_mul(2)));
    assert_eq!(store.array_int_1d(a3, 3), Some(i64::MAX.wrapping_mul(3)));
}
