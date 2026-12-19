use yu_save::error::code;
use yu_save::state::SaveState;
use yu_vm::event::VarSnapshot;
use yu_vm::value::ElemType;
use yu_vm::value::Value;
use yu_vm::value::VarRef;
use yu_vm::value::VarSpace;

use super::image_block_uses_0479_layout_tests::temp_root;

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

pub(super) fn int_snapshot(vals: &[i64], dims: &[u32]) -> VarSnapshot {
    VarSnapshot {
        ty: ElemType::Int,
        dims: dims.to_vec(),
        data: vals.iter().map(|&v| Value::Int(v)).collect(),
    }
}

#[test]
fn reserve_snapshots_value_and_saveend_clears() {
    let mut state = SaveState::new("target/tmp/sv-unit-1", false);
    state
        .reserve(12, VarRef::new(VarSpace::At, 0x0a43), &int_snapshot(&[7, 9], &[2]))
        .expect("reserve");
    assert_eq!(state.reservations_len(), 1);
    let snap = state.snapshot();
    assert_eq!(snap.reservations[0].dno, 12);
    assert_eq!(snap.reservations[0].btype, 0);
    assert_eq!(snap.reservations[0].var_id, 0x0a43);
    assert_eq!(
        snap.reservations[0].snap.as_ref().expect("snap").data,
        vec![Value::Int(7), Value::Int(9)]
    );
    assert_eq!(snap.save_calls, 1);

    state
        .reserve(12, VarRef::new(VarSpace::At, 1), &int_snapshot(&[1], &[]))
        .expect("reserve again");
    assert_eq!(state.reservations_len(), 1);
    assert_eq!(state.snapshot().reservations[0].var_id, 1);
    state.save_end();
    assert_eq!(state.reservations_len(), 0);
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

    state.set_container_version(0x1e0);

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
    state
        .reserve_group(3, ElemType::Int, 2, &[(1161, int_snapshot(&[1, 2], &[2]))])
        .expect("reserve group");
    state.flush("gsd-test.sd").expect("flush");
    assert!(root.join("gsd-test.sd").exists());

    assert_eq!(
        state.reservations_len(),
        0,
        "block snapshots must be released after flush"
    );

    let block = state.load_block("gsd-test.sd", 1).expect("load 1");
    assert_eq!(block.vars.len(), 1);
    assert!(block.vars[0].var.is_none());
    assert_eq!(
        block.vars[0].snap.data,
        vec![Value::Int(0), Value::Int(6), Value::Int(0)]
    );
    let block = state.load_block("gsd-test.sd", 3).expect("load 3");
    assert_eq!(block.vars.len(), 1);
    assert_eq!(block.vars[0].var, Some(VarRef::new(VarSpace::At, 1161)));
    assert_eq!(block.vars[0].snap.data, vec![Value::Int(1), Value::Int(2)]);

    let bytes = std::fs::read(root.join("gsd-test.sd")).unwrap();
    let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"gsd-test.sd").expect("parse");
    assert_eq!(save.entries.len(), 3);
    assert_eq!(save.entry(1).expect("dno1").var_id, 2264);
    assert_eq!(save.entry(2).expect("dno2").var_id, 1112);
    assert_eq!(save.entry(3).expect("dno3").btype, 2);
    assert_eq!(save.entry(2).expect("dno2").var_id, 1112);
    state.save_end();
    assert_eq!(state.reservations_len(), 0);
}

#[test]
fn flush_releases_blocks_before_next_file() {
    let root = temp_root("sv-flush-scope");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("root");
    let mut state = SaveState::new(&root, true);
    state.set_container_version(0x1e0);
    state
        .reserve(
            5,
            VarRef::new(VarSpace::At, 1180),
            &int_snapshot(&[9, 9, 9, 9], &[2, 2]),
        )
        .expect("reserve main block");
    state.flush("main-test.sd").expect("flush main");
    assert_eq!(
        state.reservations_len(),
        0,
        "block snapshots must be released after flush"
    );

    state
        .reserve(1, VarRef::new(VarSpace::At, 6686), &int_snapshot(&[1, 1, 1, 1], &[4]))
        .expect("reserve kidoku block");
    state.flush("kidoku-test.sd").expect("flush kidoku");

    let bytes = std::fs::read(root.join("kidoku-test.sd")).expect("read kidoku");
    let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"kidoku-test.sd").expect("parse");
    assert_eq!(save.entries.len(), 1, "kidoku must not take blocks from the main save");
    assert_eq!(save.entry(1).expect("dno1").var_id, 6686);

    let bytes = std::fs::read(root.join("main-test.sd")).expect("read main");
    let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"main-test.sd").expect("parse");
    assert_eq!(save.entries.len(), 1);
    assert_eq!(save.entry(5).expect("dno5").var_id, 1180);
}

#[test]
fn load_missing_file_is_reported() {
    let mut state = SaveState::new("target/tmp/sv-unit-7", false);
    let err = state.load_block("none.sd", 1).expect_err("missing");
    assert_eq!(err.code, code::FILE_MISSING);
}

#[test]
fn legacy_layout_learned_from_disk_allows_high_dno_and_rewrites_exactly() {
    let root = temp_root("sv-unit-legacy");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let initial = {
        let mut data = Vec::new();
        data.extend_from_slice(&3i64.to_le_bytes());
        data.extend_from_slice(&4i64.to_le_bytes());
        let value = yu_format::save::yssd::YssdValue {
            ty: yu_format::save::yssd::YssdValueType::Int,
            dims: vec![2],
            data,
        };
        let mut writer = yu_format::save::yssd::YssdLegacyWriter::new(0x107);
        writer.set_block(1, 0, 0, 0, value.to_bytes());
        writer.build()
    };
    std::fs::write(root.join("gsd.sd"), &initial).unwrap();

    let mut state = SaveState::new(&root, true);
    state.refresh_slots();
    assert_eq!(state.container_layout(), yu_format::save::yssd::YssdLayout::Legacy);
    assert_eq!(state.dno_limit(), u32::MAX);

    state.flush("gsd.sd").expect("rewrite gsd");
    assert_eq!(std::fs::read(root.join("gsd.sd")).unwrap(), initial);

    state
        .reserve(2010, VarRef::new(VarSpace::Dollar, 1112), &int_snapshot(&[7, 8], &[2]))
        .expect("reserve dno 2010");
    let image = yu_vm::event::CapturedImage {
        width: 4,
        height: 3,
        rgba: (0..48).map(|i| (i * 5) as u8).collect(),
    };
    state.reserve_image(2, &image).expect("reserve thumb");
    state.flush("save002.sd").expect("flush legacy save");
    let bytes = std::fs::read(root.join("save002.sd")).unwrap();
    assert_eq!(&bytes[0x0c..0x10], &[0, 0, 0, 0], "legacy header +0x0C = 0");
    let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"save002.sd").unwrap();
    assert_eq!(save.layout, yu_format::save::yssd::YssdLayout::Legacy);
    assert!(save.entry(2010).is_some(), "high DNO not written");
    assert_eq!(save.entry(2).expect("thumb").btype, 1, "thumbnail block type");
    let block = state.load_block("save002.sd", 2010).expect("load 2010");
    assert_eq!(block.vars[0].snap.dims, vec![2]);
    assert_eq!(block.vars[0].snap.data, vec![Value::Int(7), Value::Int(8)]);
    assert_eq!(state.load_image("save002.sd", 2).expect("load thumb"), image);
}
