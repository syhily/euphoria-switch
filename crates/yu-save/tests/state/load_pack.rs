use yu_model::event::VarSnapshot;
use yu_model::value::ElemType;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_save::error::code;
use yu_save::state::SaveState;

#[test]
fn load_mem_pack_reads_official_500_slot_layout() {
    let root = std::path::PathBuf::from("target/tmp/sv-mem-pack-load");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create root");
    let raw0 = b"slot0-container".to_vec();
    let raw499 = b"slot499-container".to_vec();
    let mut body = Vec::new();
    let mut packed_total = 0u32;
    let mut unpacked_total = 0u32;
    for slot in 0..500u32 {
        let raw = match slot {
            0 => Some(raw0.as_slice()),
            499 => Some(raw499.as_slice()),
            _ => None,
        };
        let (raw_len, comp) = match raw {
            Some(raw) => (
                u32::try_from(raw.len()).unwrap(),
                yu_format::save::yssd::zlib_compress_level1(raw),
            ),
            None => (0, Vec::new()),
        };
        let comp_len = u32::try_from(comp.len()).unwrap();
        packed_total += 8 + comp_len;
        unpacked_total += 8 + raw_len;
        body.extend_from_slice(&raw_len.to_le_bytes());
        body.extend_from_slice(&comp_len.to_le_bytes());
        body.extend_from_slice(&comp);
    }
    let mut packed = vec![0u8, 1, 0, 0];
    packed.extend_from_slice(&packed_total.to_le_bytes());
    packed.extend_from_slice(&unpacked_total.to_le_bytes());
    packed.extend_from_slice(&body);

    let mut writer = yu_format::save::yssd::YssdWriter::new(0x1e0);
    writer.set_block(1024, packed);
    std::fs::write(root.join("save70000.sd"), writer.build()).expect("write pack");

    let mut state = SaveState::new(&root, false);
    state.mem_slots.insert(90_001, b"high-slot".to_vec());
    state.load_mem_pack("save70000.sd").expect("load pack");
    assert_eq!(state.mem_slot(0), Some(raw0.as_slice()));
    assert_eq!(state.mem_slot(499), Some(raw499.as_slice()));
    assert_eq!(state.mem_slot(1), None, "empty slots must not create slots");
    assert_eq!(
        state.mem_slot(90_001),
        Some(b"high-slot".as_slice()),
        "the pack covers 0..499 only; high sparse slots are kept"
    );
    assert_eq!(state.mem_slots_len(), 3);
}

#[test]
#[ignore = "run manually with YURIS_OFFICIAL_SAVE=<official player .sd>"]
fn official_player_save_pack_loads() {
    let Ok(path) = std::env::var("YURIS_OFFICIAL_SAVE") else {
        eprintln!("skip: YURIS_OFFICIAL_SAVE not set");
        return;
    };
    let path = std::path::PathBuf::from(path);
    let root = path.parent().expect("official save parent directory").to_path_buf();
    let file = path
        .file_name()
        .expect("official save file name")
        .to_string_lossy()
        .into_owned();
    let bytes = std::fs::read(&path).expect("read official save");
    let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"official").expect("parse");
    let official = save.entry(1024).expect("DNO=1024").compressed.clone();
    let mut state = SaveState::new(root, false);
    state.load_mem_pack(&file).expect("official 500-slot pack");
    let used: Vec<u32> = state.mem_slots.keys().copied().filter(|slot| *slot < 500).collect();
    assert!(
        !used.is_empty(),
        "an official player save should have a non-empty memory slot"
    );
    for slot in used {
        let raw = state.mem_slot(slot).expect("slot");
        assert_eq!(&raw[..4], b"YSSD", "slot {slot} should be a complete YSSD container");
    }

    state.pack_mem().expect("repack");
    let packed = state.packed_mem().expect("packed");
    assert_eq!(
        &packed[12..],
        official.as_slice(),
        "the repacked payload should be byte-identical to the official one"
    );
    assert_eq!(&packed[..4], &[0, 1, 0, 0]);
    assert_eq!(
        u32::from_le_bytes(packed[4..8].try_into().unwrap()),
        official.len() as u32,
        "packed_total"
    );
}

#[test]
#[ignore = "run manually with YURIS_OFFICIAL_SAVE=<official player .sd>"]
fn official_save_flush_preserves_all_blocks() {
    let Ok(path) = std::env::var("YURIS_OFFICIAL_SAVE") else {
        eprintln!("skip: YURIS_OFFICIAL_SAVE not set");
        return;
    };
    let path = std::path::PathBuf::from(path);
    let file = path
        .file_name()
        .expect("official save file name")
        .to_string_lossy()
        .into_owned();
    let bytes = std::fs::read(&path).expect("read official save");
    let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"official").expect("parse");
    let tmp = std::path::PathBuf::from("target/tmp/sv-official-preserve");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).expect("create tmp");
    std::fs::write(tmp.join(&file), &bytes).expect("seed");
    let mut state = SaveState::new(&tmp, true);
    state.flush(&file).expect("flush");
    let rewritten = std::fs::read(tmp.join(&file)).expect("read rewritten");
    let rewritten = yu_format::save::yssd::YssdSave::parse(&rewritten, b"rewritten").expect("parse rewritten");
    assert_eq!(
        rewritten.entries.len(),
        save.entries.len(),
        "the block count must not change"
    );
    for entry in &save.entries {
        let got = rewritten
            .entry(entry.dno)
            .unwrap_or_else(|| panic!("DNO={} lost", entry.dno));
        assert_eq!(
            (got.btype, got.strict, got.var_id),
            (entry.btype, entry.strict, entry.var_id),
            "the DNO={} block header must be preserved",
            entry.dno
        );
        assert_eq!(
            got.compressed, entry.compressed,
            "DNO={} payload must be preserved byte-for-byte",
            entry.dno
        );
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
#[ignore = "run manually with YURIS_OFFICIAL_SAVE=<official v555 player .sd>"]
fn official_v555_thumbnail_recompresses_byte_exact() {
    let Ok(path) = std::env::var("YURIS_OFFICIAL_SAVE") else {
        eprintln!("skip: YURIS_OFFICIAL_SAVE not set");
        return;
    };
    let bytes = std::fs::read(&path).expect("read official save");
    let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"official").expect("parse");
    let Some(entry) = save.entry(3) else {
        eprintln!("skip: official save has no DNO=3 thumbnail");
        return;
    };
    let raw = entry.decompress(b"official").expect("decompress DNO=3");
    let a_len = u32::from_le_bytes(raw[0..4].try_into().unwrap()) as usize;
    if a_len != yu_save::image_block::LAYOUT_V555.descriptor_len {
        eprintln!("skip: DNO=3 descriptor A={a_len} is not v555 layout");
        return;
    }
    let body = yu_format::save::yssd::encode_block_body_zlib9(entry.btype, entry.strict, entry.var_id, &raw);
    assert_eq!(
        &body[12..],
        entry.compressed.as_slice(),
        "DNO=3 compressed stream must match official bytes exactly"
    );
}

#[test]
fn mem_save_roundtrips_container_without_disk() {
    let root = std::path::PathBuf::from("target/tmp/sv-mem-unit");
    let _ = std::fs::remove_dir_all(&root);
    let mut state = SaveState::new(&root, false);
    state.set_container_version(0x1e0);
    state
        .reserve(
            7,
            VarRef::new(VarSpace::At, 0x0a43),
            &VarSnapshot {
                ty: ElemType::Int,
                dims: vec![2],
                data: vec![Value::Int(11), Value::Int(22)],
            },
        )
        .expect("reserve");

    state.save_mem(90_001).expect("save mem");
    assert_eq!(state.mem_slots_len(), 1);
    assert!(!root.exists() || std::fs::read_dir(&root).unwrap().next().is_none());

    let bytes = state.mem_slot(90_001).expect("slot").to_vec();
    let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"mem[90001]").expect("parse");
    assert_eq!(save.version, 0x1e0);
    assert_eq!(save.entries.len(), 1);
    assert_eq!(save.entry(7).expect("dno7").var_id, 0x0a43);

    let block = state.load_block_mem(90_001, 7).expect("load mem");
    assert_eq!(block.vars.len(), 1);
    assert_eq!(block.vars[0].snap.data, vec![Value::Int(11), Value::Int(22)]);

    let err = state.load_block_mem(90_002, 7).expect_err("missing");
    assert_eq!(err.code, code::MEM_MISSING);

    state.save_end();
    assert_eq!(state.reservations_len(), 0);
    assert_eq!(state.mem_slots_len(), 1);
}
