use std::path::Path;
use std::path::PathBuf;

use yu_save::error::code;
use yu_save::state::SaveState;
use yu_vm::value::VarRef;
use yu_vm::value::VarSpace;

use super::fileact_exec_is_host_policy_info_tests::int_snapshot;
use super::image_block_uses_0479_layout_tests::temp_root;

#[test]
fn official_style_save_teaches_image_layout_and_var_id() {
    let root = temp_root("sv-unit-learn-layout");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let image = yu_vm::event::CapturedImage {
        width: 2,
        height: 2,
        rgba: vec![0x40; 16],
    };
    let value = yu_format::save::yssd::YssdValue {
        ty: yu_format::save::yssd::YssdValueType::Int,
        dims: Vec::new(),
        data: 5i64.to_le_bytes().to_vec(),
    };
    let mut writer = yu_format::save::yssd::YssdWriter::new(0x00c0);
    writer.set_block(1, yu_format::save::yssd::encode_block_body(0, 1, 0, &value.to_bytes()));
    writer.set_block(
        3,
        yu_format::save::yssd::encode_block_body(
            1,
            1,
            0,
            &yu_save::image_block::encode(&image, yu_save::image_block::LAYOUT_0292),
        ),
    );
    std::fs::write(root.join("save00001.sd"), writer.build()).unwrap();

    let mut state = SaveState::new(&root, true);
    state.refresh_slots();
    assert_eq!(
        state.effective_image_layout(0x00c0),
        Some(yu_save::image_block::LAYOUT_0292),
        "the mirror layout must be learned from official saves, not from the static 0xC0 table (0x5F0)"
    );
    assert_eq!(
        state.learned_btype0_var_id,
        Some(yu_save::profile::Btype0VarId::Zero),
        "official 0.289 btype0 var_id is all zeros"
    );

    state
        .reserve(1, VarRef::new(VarSpace::Dollar, 1112), &int_snapshot(&[1], &[]))
        .unwrap();
    state.reserve_image(3, &image).unwrap();
    state.flush("save00002.sd").unwrap();
    let bytes = std::fs::read(root.join("save00002.sd")).unwrap();
    let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"save00002.sd").unwrap();
    assert_eq!(save.entry(1).expect("dno1").var_id, 0, "var_id policy");
    let raw = save.entry(3).expect("dno3").decompress(b"x").unwrap();
    assert_eq!(
        u32::from_le_bytes(raw[0..4].try_into().unwrap()),
        0x2b0,
        "the image A segment must match the official sample"
    );
}

#[test]
fn refresh_slots_reads_container_facts() {
    let payload = yu_format::save::yssd::YssdValue {
        ty: yu_format::save::yssd::YssdValueType::Int,
        dims: Vec::new(),
        data: 5i64.to_le_bytes().to_vec(),
    };
    let mut writer = yu_format::save::yssd::YssdWriter::new(0x1e0);
    writer.set_block(
        1,
        yu_format::save::yssd::encode_block_body(0, 1, 0x0a43, &payload.to_bytes()),
    );
    let bytes = writer.build();
    let root = temp_root("sv-unit-4");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("t.sd"), &bytes).unwrap();

    let mut state = SaveState::new(&root, false);
    state.refresh_slots();
    let slots: Vec<_> = state.slots().collect();
    assert_eq!(slots.len(), 1);
    assert_eq!(slots[0].name, "t.sd");
    assert_eq!(slots[0].blocks, 1);
    assert_eq!(slots[0].dnos.get(&1), Some(&0x0a43));
}

fn write_minimal_sd(path: &Path, version: u32) {
    let payload = yu_format::save::yssd::YssdValue {
        ty: yu_format::save::yssd::YssdValueType::Int,
        dims: Vec::new(),
        data: 400i64.to_le_bytes().to_vec(),
    };
    let mut writer = yu_format::save::yssd::YssdWriter::new(version);
    writer.set_block(
        1,
        yu_format::save::yssd::encode_block_body(0, 1, 0x0a43, &payload.to_bytes()),
    );
    std::fs::write(path, writer.build()).unwrap();
}

fn sd_version(path: &Path) -> u32 {
    let bytes = std::fs::read(path).unwrap();
    yu_format::save::yssd::YssdSave::parse(&bytes, b"t.sd").unwrap().version
}

#[test]
fn new_slot_uses_learned_official_version() {
    let root = temp_root("sv-learned-version");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    write_minimal_sd(&root.join("gsd.sd"), 0x138);

    let mut state = SaveState::new(&root, true);
    state.refresh_slots();
    assert_eq!(state.container_version(), Some(0x138));
    state
        .reserve(1, VarRef::new(VarSpace::At, 1), &int_snapshot(&[400], &[]))
        .expect("reserve");
    state.flush("save00002.sd").expect("flush");
    assert_eq!(sd_version(&root.join("save00002.sd")), 0x138);
}

#[test]
fn system_slot_version_beats_poisoned_player_slot() {
    let root = temp_root("sv-learned-system");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    write_minimal_sd(&root.join("gsd.sd"), 0x138);
    write_minimal_sd(&root.join("save00002.sd"), 0x1da);

    let mut state = SaveState::new(&root, true);
    state.refresh_slots();
    assert_eq!(state.container_version(), Some(0x138));
    state
        .reserve(1, VarRef::new(VarSpace::At, 1), &int_snapshot(&[1], &[]))
        .expect("reserve");
    state.flush("save00003.sd").expect("flush");
    assert_eq!(sd_version(&root.join("save00003.sd")), 0x138);
}

#[test]
fn empty_dir_falls_back_to_codec_default_version() {
    for (tag, codec, want) in [
        ("sv-default-zlib", yu_format::save::yssd::BlockCodec::Zlib, 0x1e0),
        ("sv-default-snappy", yu_format::save::yssd::BlockCodec::Snappy, 0x1e1),
    ] {
        let root = temp_root(tag);
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut state = SaveState::new(&root, true);
        state.set_block_codec(codec);
        state
            .reserve(1, VarRef::new(VarSpace::At, 1), &int_snapshot(&[7], &[]))
            .expect("reserve");
        state.flush("save00001.sd").expect("flush");
        assert_eq!(sd_version(&root.join("save00001.sd")), want);
        assert!(
            state.take_diags().iter().any(|d| d.detail.contains("falls back")),
            "the fallback version must leave a diagnostic"
        );
    }
}

#[test]
fn injected_official_version_wins_over_learned() {
    let root = temp_root("sv-injected-version");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    write_minimal_sd(&root.join("gsd.sd"), 0x1da);

    let mut state = SaveState::new(&root, true);
    state.set_container_version(0x138);
    state.refresh_slots();
    state
        .reserve(1, VarRef::new(VarSpace::At, 1), &int_snapshot(&[1], &[]))
        .expect("reserve");
    state.flush("save00002.sd").expect("flush");
    assert_eq!(sd_version(&root.join("save00002.sd")), 0x138);
}

#[test]
fn fs_device_save_root_is_absolute() {
    let state = SaveState::new("save:/", false);
    assert_eq!(
        state.confined_path("save:/save00001.sd").unwrap(),
        PathBuf::from("save:/save00001.sd")
    );
}

#[test]
fn confined_path_rejects_escape() {
    let state = SaveState::new("target/tmp/sv-unit-5", false);
    assert_eq!(
        state.confined_path("../outside.sd").unwrap_err().code,
        code::PATH_ESCAPE
    );
    #[cfg(windows)]
    assert_eq!(state.confined_path("C:\\abs.sd").unwrap_err().code, code::PATH_ESCAPE);
    assert_eq!(state.confined_path("").unwrap_err().code, code::ARG_MISSING);
}

#[test]
fn confined_path_maps_relative_save_prefix_into_root() {
    let root = temp_root("sv-unit-rel");
    std::fs::create_dir_all(&root).unwrap();
    let state = SaveState::new(&root, false);
    assert_eq!(state.confined_path("save/save001.sd").unwrap(), root.join("save001.sd"));
    assert_eq!(
        state.confined_path("save\\save001.sd").unwrap(),
        root.join("save001.sd")
    );

    assert_eq!(
        state.confined_path("save//save001.sd").unwrap(),
        root.join("save001.sd")
    );

    assert_eq!(state.confined_path("gsd.sd").unwrap(), root.join("gsd.sd"));

    assert_eq!(state.confined_path("save/../x.sd").unwrap_err().code, code::PATH_ESCAPE);

    #[cfg(windows)]
    assert_eq!(
        state.confined_path("C:/Windows/x.sd").unwrap_err().code,
        code::PATH_ESCAPE
    );
    for escape in ["/etc/passwd", "//server/share/x.sd"] {
        assert_eq!(
            state.confined_path(escape).unwrap_err().code,
            code::PATH_ESCAPE,
            "the absolute form must be rejected: {escape}"
        );
    }
}

#[test]
fn image_block_roundtrips_through_container() {
    let root = temp_root("sv-unit-image");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut state = SaveState::new(&root, true);
    state.set_container_version(0x1e0);
    let image = yu_vm::event::CapturedImage {
        width: 4,
        height: 3,
        rgba: (0..48).map(|i| (i * 5) as u8).collect(),
    };
    state.reserve_image(3, &image).expect("reserve");
    state.flush("thumb.sd").expect("flush");

    let bytes = std::fs::read(root.join("thumb.sd")).unwrap();
    let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"thumb.sd").unwrap();
    let entry = save.entry(3).expect("DNO3");
    assert_eq!(entry.btype, 1);
    let raw = entry.decompress(b"thumb.sd").unwrap();
    assert_eq!(&raw[0..4], &1600u32.to_le_bytes());
    assert_eq!(&raw[4..8], &(4u32 * 3 * 4).to_le_bytes());
    assert_eq!(raw.len(), 8 + 1600 + 48);

    let back = state.load_image("thumb.sd", 3).expect("load_image");
    assert_eq!(back, image);
    let _ = std::fs::remove_dir_all(&root);
}
