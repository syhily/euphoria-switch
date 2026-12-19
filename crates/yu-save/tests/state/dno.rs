use yu_model::event::VarSnapshot;
use yu_model::value::ElemType;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_save::error::code;
use yu_save::state::SaveState;

#[test]
fn dno_1024_is_ordinary_and_v555_rejects_duplicate_reservation() {
    let root = std::path::PathBuf::from("target/tmp/sv-dno1024-ordinary");
    let snap = VarSnapshot {
        ty: ElemType::Int,
        dims: Vec::new(),
        data: vec![Value::Int(7)],
    };
    let mut v555 = SaveState::new(&root, false);
    v555.set_duplicate_dno_error(true);
    v555.reserve(1024, VarRef::new(VarSpace::At, 0x0a43), &snap)
        .expect("v555 ordinary DNO=1024 must be accepted (no 0x400 special case)");
    let err = v555
        .reserve(1024, VarRef::new(VarSpace::At, 0x0a43), &snap)
        .expect_err("v555 duplicate reservation in one window must error");
    assert_eq!(err.code, code::ARG_RANGE);

    let mut legacy = SaveState::new(&root, false);
    legacy
        .reserve(1024, VarRef::new(VarSpace::At, 0x0a43), &snap)
        .expect("in legacy versions 1024 is an ordinary block");
    legacy
        .reserve(1024, VarRef::new(VarSpace::At, 0x0a43), &snap)
        .expect("legacy same-DNO still replaces");
}

#[test]
fn file_flush_preserves_existing_blocks_not_reserved() {
    let root = std::path::PathBuf::from("target/tmp/sv-preserve-blocks");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("save")).expect("create save dir");
    let old_dno4 = yu_format::save::yssd::encode_block_body(0, 1, 0x0a44, b"old-line");
    let old_dno1001 = yu_format::save::yssd::encode_block_body(0, 1, 0x0a45, b"old-info");
    let mut writer = yu_format::save::yssd::YssdWriter::new(0x1e0);
    writer.set_block(4, old_dno4.clone());
    writer.set_block(1001, old_dno1001);
    std::fs::write(root.join("save/kidoku.sd"), writer.build()).expect("seed");

    let snap = VarSnapshot {
        ty: ElemType::Int,
        dims: Vec::new(),
        data: vec![Value::Int(7)],
    };
    let mut state = SaveState::new(root.join("save"), true);
    state.set_container_version(0x1e0);
    state.set_block_codec(yu_format::save::yssd::BlockCodec::Zlib);
    state.reserve(1001, VarRef::new(VarSpace::At, 0x0a45), &snap).unwrap();
    state.flush("kidoku.sd").expect("flush");

    let bytes = std::fs::read(root.join("save/kidoku.sd")).expect("read");
    let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"kidoku.sd").expect("parse");
    assert_eq!(
        save.entry(4).expect("DNO4 preserved").compressed,
        old_dno4[12..],
        "unreserved DNO=4 must be preserved byte for byte"
    );
    assert_eq!(save.entry(1001).expect("DNO1001").var_id, 0x0a45);
    assert_ne!(
        save.entry(1001).expect("DNO1001").compressed,
        yu_format::save::yssd::encode_block_body(0, 1, 0x0a45, b"old-info")[12..],
        "reserved blocks must be overwritten by the new snapshot"
    );
}

#[test]
fn mem_99999_pack_is_written_to_next_file_save_only() {
    let root = std::path::PathBuf::from("target/tmp/sv-mem-pack-file");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create root");
    let snap = VarSnapshot {
        ty: ElemType::Int,
        dims: Vec::new(),
        data: vec![Value::Int(7)],
    };
    let mut state = SaveState::new(&root, true);
    state.set_container_version(0x1e0);
    state.set_block_codec(yu_format::save::yssd::BlockCodec::Zlib);
    state.reserve(1, VarRef::new(VarSpace::At, 0x0a43), &snap).unwrap();
    state.save_mem(0).expect("save mem");
    state.pack_mem().expect("pack");
    let packed = state.packed_mem().expect("packed").to_vec();

    state.flush("save50001.sd").expect("player flush");
    let bytes = std::fs::read(root.join("save50001.sd")).expect("read");
    let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"save50001").expect("parse");
    let entry = save.entry(1024).expect("DNO=1024");
    assert_eq!((entry.btype, entry.strict, entry.var_id), (0, 1, 0));
    assert_eq!(
        entry.compressed,
        packed[12..],
        "payload = block body minus the 12-byte header"
    );
    assert_eq!(
        entry.compressed.len() as u32,
        u32::from_le_bytes(packed[4..8].try_into().unwrap()),
        "block header clen = packed_total of the pack"
    );
    assert_eq!(
        entry.ulen,
        u32::from_le_bytes(packed[8..12].try_into().unwrap()),
        "block header ulen = unpacked_total of the pack"
    );

    state.flush("config.sd").expect("system flush");
    let bytes = std::fs::read(root.join("config.sd")).expect("read");
    let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"config.sd").expect("parse");
    assert!(save.entry(1024).is_none(), "system saves must not carry a memory pack");

    assert_eq!(
        save.entries.len(),
        0,
        "system saves must not inherit blocks from memory saves"
    );
}

#[test]
fn mem_pack_stages_dno_1024_and_rejects_later_reservation() {
    let root = std::path::PathBuf::from("target/tmp/sv-mem-pack-dup");
    let snap = VarSnapshot {
        ty: ElemType::Int,
        dims: Vec::new(),
        data: vec![Value::Int(7)],
    };
    let mut state = SaveState::new(&root, false);
    state.set_duplicate_dno_error(true);
    state.pack_mem().expect("pack");
    let err = state
        .reserve(1024, VarRef::new(VarSpace::At, 0x0a43), &snap)
        .expect_err("the pack staged 1024; an ordinary 1024 must report a duplicate");
    assert_eq!(err.code, code::ARG_RANGE);
}

#[test]
fn mem_pack_after_ordinary_1024_overwrites_pack_block() {
    let root = std::path::PathBuf::from("target/tmp/sv-mem-pack-overwrite");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create root");
    let snap = VarSnapshot {
        ty: ElemType::Int,
        dims: Vec::new(),
        data: vec![Value::Int(7)],
    };
    let mut state = SaveState::new(&root, true);
    state.set_container_version(0x1e0);
    state.set_block_codec(yu_format::save::yssd::BlockCodec::Zlib);
    state.set_duplicate_dno_error(true);
    state
        .reserve(1024, VarRef::new(VarSpace::At, 0x0a43), &snap)
        .expect("ordinary 1024 first");
    state.pack_mem().expect("pack after");
    let packed = state.packed_mem().expect("packed").to_vec();
    state.flush("save00002.sd").expect("flush");
    let bytes = std::fs::read(root.join("save00002.sd")).expect("read");
    let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"save00002").expect("parse");
    let entry = save.entry(1024).expect("DNO=1024");
    assert_eq!(
        entry.compressed,
        packed[12..],
        "a later pack must overwrite the ordinary 1024 block, not the ordinary snapshot"
    );
    let diags = state.take_diags();
    assert!(
        diags.iter().any(|d| d
            .detail
            .contains("memory pack overwrites DNO=1024 reserved in the same window")),
        "the overwrite must leave a trace (official is silent): {:?}",
        diags
    );
}

#[test]
fn mem_save_consumes_staged_pack() {
    let root = std::path::PathBuf::from("target/tmp/sv-mem-pack-memsave");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create root");
    let mut state = SaveState::new(&root, true);
    state.set_container_version(0x1e0);
    state.set_block_codec(yu_format::save::yssd::BlockCodec::Zlib);
    state.pack_mem().expect("pack");
    state.save_mem(5).expect("SAVE[MEM=5] consumes the staged buffer");
    let mem_bytes = state.mem_slot(5).expect("memory slot");
    let mem_save = yu_format::save::yssd::YssdSave::parse(mem_bytes, b"mem5").expect("parse mem slot");
    assert!(
        mem_save.entry(1024).is_some(),
        "the memory slot container must carry the DNO=1024 pack from the current block buffer"
    );
    state.flush("save00003.sd").expect("flush");
    let bytes = std::fs::read(root.join("save00003.sd")).expect("read");
    let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"save00003").expect("parse");
    assert!(
        save.entry(1024).is_none(),
        "MEM saves clear the block buffer; later file saves must not carry the pack"
    );
}

#[test]
fn save_end_discards_unflushed_pack() {
    let root = std::path::PathBuf::from("target/tmp/sv-mem-pack-saveend");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create root");
    let mut state = SaveState::new(&root, true);
    state.set_container_version(0x1e0);
    state.set_block_codec(yu_format::save::yssd::BlockCodec::Zlib);
    state.pack_mem().expect("pack");
    state.save_end();
    state.flush("save00004.sd").expect("flush after SAVEEND");
    let bytes = std::fs::read(root.join("save00004.sd")).expect("read");
    let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"save00004").expect("parse");
    assert!(
        save.entry(1024).is_none(),
        "SAVEEND released the block buffer; the pack must not reach the next file save"
    );
}

#[test]
fn empty_mem_pack_is_4000_zero_bytes() {
    let root = std::path::PathBuf::from("target/tmp/sv-mem-pack-empty");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create root");
    let mut state = SaveState::new(&root, true);
    state.set_container_version(0x1e0);
    state.set_block_codec(yu_format::save::yssd::BlockCodec::Zlib);
    state.pack_mem().expect("pack");
    assert!(
        state.packed_mem().expect("packed")[12..].iter().all(|&b| b == 0),
        "the empty pack entry region must be 500*8 zero bytes"
    );
    state.flush("save50001.sd").expect("flush");
    let bytes = std::fs::read(root.join("save50001.sd")).expect("read");
    let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"save50001").expect("parse");
    let entry = save.entry(1024).expect("DNO=1024");
    assert_eq!(entry.ulen, 4000);
    assert_eq!(entry.compressed.len(), 4000);
    assert!(entry.compressed.iter().all(|&b| b == 0));
}
