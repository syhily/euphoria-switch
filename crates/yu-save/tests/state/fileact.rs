use yu_model::event::VarSnapshot;
use yu_model::value::ElemType;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_save::error::code;
use yu_save::state::ReservedFact;
use yu_save::state::SaveState;

use crate::support::int_snapshot;
use crate::support::temp_root;

#[test]
fn fileact_exec_is_host_policy_info() {
    let mut state = SaveState::new("target/tmp/sv-exec-info", false);
    let flag = Value::Int(1);
    state.apply_fileact(7, &[("EXEC".to_string(), &flag)]);
    let diags = state.take_diags();
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].code.as_ref(), code::EXEC_REFUSED);
    assert_eq!(diags[0].severity.as_str(), "Info");
    assert!(diags[0].detail.contains("host security policy"), "{}", diags[0].detail);
}

#[test]
fn reserve_snapshots_value_and_saveend_clears() {
    let mut state = SaveState::new("target/tmp/sv-unit-1", false);
    state
        .reserve(12, VarRef::new(VarSpace::At, 0x0a43), &int_snapshot(&[7, 9], &[2]))
        .expect("reserve");
    assert_eq!(state.snapshot().reservations.len(), 1);
    let snap = state.snapshot();
    assert_eq!(snap.reservations[0].dno(), 12);
    let ReservedFact::Variable { snap: s, .. } = &snap.reservations[0] else {
        panic!("expected variable reservation");
    };
    assert_eq!(s.data, vec![Value::Int(7), Value::Int(9)]);
    assert_eq!(snap.save_calls, 1);

    state.save_end();
    assert_eq!(state.snapshot().reservations.len(), 0);
    assert_eq!(state.snapshot().saveend_calls, 1);
}

#[test]
fn flush_is_refused_on_readonly_root() {
    let root = temp_root("sv-unit-2-must-not-exist");
    let mut state = SaveState::new(&root, true);
    state
        .reserve(1, VarRef::new(VarSpace::At, 5), &int_snapshot(&[5], &[]))
        .expect("reserve");

    state.writable = false;
    let err = state.flush("n1.sd").expect_err("refused");
    assert_eq!(err.code, code::WRITE_REFUSED);
    assert!(!root.join("n1.sd").exists());
}

#[test]
fn flush_writes_official_container_and_load_roundtrips() {
    let root = temp_root("sv-unit-6");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut state = SaveState::new(&root, true);

    state
        .reserve(1, VarRef::new(VarSpace::At, 2264), &int_snapshot(&[0, 6, 0], &[3]))
        .expect("reserve int");
    let str_snap = VarSnapshot {
        ty: ElemType::Str,
        dims: Vec::new(),
        data: vec![Value::Str("テスト".as_bytes().to_vec())],
    };
    state
        .reserve(2, VarRef::new(VarSpace::Dollar, 1112), &str_snap)
        .expect("reserve str");
    let image = yu_model::event::CapturedImage {
        width: 2,
        height: 1,
        rgba: vec![1, 2, 3, 255, 4, 5, 6, 255],
    };
    state.reserve_image(3, &image).expect("reserve image");
    state.flush("save00003.sd").expect("flush");
    assert!(root.join("save00003.sd").exists());
    assert_eq!(state.snapshot().reservations.len(), 0);

    let block = state.load_var("save00003.sd", 1).expect("load 1");
    assert_eq!(block.data, vec![Value::Int(0), Value::Int(6), Value::Int(0)]);
    let block = state.load_var("save00003.sd", 2).expect("load 2");
    assert_eq!(block.data, str_snap.data);
    assert_eq!(state.load_image("save00003.sd", 3).expect("load image 3"), image);

    let bytes = std::fs::read(root.join("save00003.sd")).unwrap();
    let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"save00003.sd").expect("parse");
    assert_eq!(save.entries.len(), 3);
    assert_eq!(save.entry(1).expect("dno1").btype, 0);
    assert_eq!(save.entry(3).expect("dno3").btype, 1);
}

#[test]
fn flush_releases_blocks_before_next_file() {
    let root = temp_root("sv-flush-scope");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("root");
    let mut state = SaveState::new(&root, true);
    state
        .reserve(
            5,
            VarRef::new(VarSpace::At, 1180),
            &int_snapshot(&[9, 9, 9, 9], &[2, 2]),
        )
        .expect("reserve main block");
    state.flush("main-test.sd").expect("flush main");
    assert_eq!(state.snapshot().reservations.len(), 0);

    state
        .reserve(1, VarRef::new(VarSpace::At, 6686), &int_snapshot(&[1, 1, 1, 1], &[4]))
        .expect("reserve kidoku block");
    state.flush("kidoku-test.sd").expect("flush kidoku");

    assert_eq!(state.load_var("kidoku-test.sd", 1).unwrap().data.len(), 4);
    assert!(state.load_var("kidoku-test.sd", 5).is_err());
    assert_eq!(state.load_var("main-test.sd", 5).unwrap().dims, vec![2, 2]);
}

#[test]
fn load_missing_file_is_reported() {
    let mut state = SaveState::new("target/tmp/sv-unit-7", false);
    let err = state.load_var("none.sd", 1).expect_err("missing");
    assert_eq!(err.code, code::FILE_MISSING);
}

#[test]
fn out_of_range_dno_is_rejected_by_save_host() {
    let mut state = SaveState::new("target/tmp/sv-dno-cap", false);
    assert_eq!(
        state
            .reserve(1025, VarRef::new(VarSpace::At, 1), &int_snapshot(&[1], &[]))
            .unwrap_err()
            .code,
        code::ARG_RANGE
    );
}
