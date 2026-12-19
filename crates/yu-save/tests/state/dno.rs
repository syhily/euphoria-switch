use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_save::error::code;
use yu_save::state::MAX_SAVE_DNO;
use yu_save::state::SaveState;

use crate::support::int_snapshot;
use crate::support::temp_root;

#[test]
fn save_dno_range_is_1_to_1024() {
    let mut state = SaveState::new(temp_root("sv-dno-range"), false);
    assert!(
        state
            .reserve(0, VarRef::new(VarSpace::At, 1), &int_snapshot(&[1], &[]))
            .is_err()
    );
    assert!(
        state
            .reserve(MAX_SAVE_DNO + 1, VarRef::new(VarSpace::At, 1), &int_snapshot(&[1], &[]))
            .is_err()
    );
    state
        .reserve(1, VarRef::new(VarSpace::At, 1), &int_snapshot(&[1], &[]))
        .unwrap();
    state
        .reserve(MAX_SAVE_DNO, VarRef::new(VarSpace::At, 1), &int_snapshot(&[1], &[]))
        .unwrap();
}

#[test]
fn duplicate_dno_in_same_window_is_rejected_until_flush_or_saveend() {
    let root = temp_root("sv-dno-dup");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut state = SaveState::new(&root, true);
    state
        .reserve(7, VarRef::new(VarSpace::At, 1), &int_snapshot(&[1], &[]))
        .unwrap();
    let err = state
        .reserve(7, VarRef::new(VarSpace::At, 1), &int_snapshot(&[2], &[]))
        .expect_err("duplicate dno rejected");
    assert_eq!(err.code, code::ARG_RANGE);

    state.save_end();
    state
        .reserve(7, VarRef::new(VarSpace::At, 1), &int_snapshot(&[2], &[]))
        .unwrap();
    state.flush("save00007.sd").unwrap();

    state
        .reserve(7, VarRef::new(VarSpace::At, 1), &int_snapshot(&[3], &[]))
        .unwrap();
    state.flush("save00007.sd").unwrap();
    let loaded = state.load_var("save00007.sd", 7).expect("load");
    assert_eq!(loaded.data, int_snapshot(&[3], &[]).data);
}

#[test]
fn flushed_container_preserves_existing_blocks_and_offsets() {
    let root = temp_root("sv-dno-preserve");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut state = SaveState::new(&root, true);
    state
        .reserve(1, VarRef::new(VarSpace::At, 10), &int_snapshot(&[10], &[]))
        .unwrap();
    state
        .reserve(3, VarRef::new(VarSpace::At, 30), &int_snapshot(&[30], &[]))
        .unwrap();
    state.flush("save00001.sd").unwrap();

    state
        .reserve(2, VarRef::new(VarSpace::At, 20), &int_snapshot(&[20], &[]))
        .unwrap();
    state.flush("save00001.sd").unwrap();

    let bytes = std::fs::read(root.join("save00001.sd")).unwrap();
    assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 0x138);
    assert_eq!(u32::from_le_bytes(bytes[12..16].try_into().unwrap()), 0x400);
    let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"save00001.sd").expect("parse");
    assert_eq!(save.entries.len(), 3);
    for dno in 1..=3u32 {
        let entry = save.entry(dno).expect("entry");
        assert_eq!(entry.btype, 0);
        assert_eq!(entry.strict, 1);
        assert_eq!(entry.var_id, 0, "474 writes var_id=0 in variable block header");
        assert_eq!(
            state.load_var("save00001.sd", dno).unwrap().data[0],
            yu_model::value::Value::Int(i64::from(dno) * 10)
        );
    }
}
