use std::path::Path;
use std::path::PathBuf;

use yu_save::error::code;
use yu_save::state::SaveState;
use yu_save::state::script_visible_root;
use yu_vm::event::VarSnapshot;
use yu_vm::value::ElemType;
use yu_vm::value::Value;
use yu_vm::value::VarRef;
use yu_vm::value::VarSpace;

use super::fileact_exec_is_host_policy_info_tests::int_snapshot;

pub(super) fn temp_root(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/tmp")
        .join(name)
}

#[test]
fn image_block_uses_0479_layout_when_container_is_0138() {
    let root = temp_root("sv-unit-image-0479");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut state = SaveState::new(&root, true);
    state.set_container_version(0x0138);
    let image = yu_vm::event::CapturedImage {
        width: 137,
        height: 102,
        rgba: vec![0x11; 137 * 102 * 4],
    };
    state.reserve_image(3, &image).expect("reserve");
    state
        .reserve(1, VarRef::new(VarSpace::At, 2264), &int_snapshot(&[7], &[1]))
        .expect("reserve int");
    state.flush("thumb0479.sd").expect("flush");
    let bytes = std::fs::read(root.join("thumb0479.sd")).unwrap();
    let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"thumb0479.sd").unwrap();
    let entry = save.entry(3).expect("DNO3");
    assert_eq!(entry.btype, 1);
    let raw = entry.decompress(b"thumb0479.sd").unwrap();
    assert_eq!(&raw[0..4], &1536u32.to_le_bytes());
    assert_eq!(&raw[4..8], &(137u32 * 102 * 4).to_le_bytes());
    let a = &raw[8..8 + 1536];
    assert_eq!(u32::from_le_bytes(a[0x70..0x74].try_into().unwrap()), 137);
    assert_eq!(u32::from_le_bytes(a[0x74..0x78].try_into().unwrap()), 102);
    assert_eq!(
        save.entry(1).expect("DNO1").var_id,
        0,
        "official 0.479 writes var_id 0 for block type 0"
    );
    let back = state.load_image("thumb0479.sd", 3).expect("load_image");
    assert_eq!(back, image);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn image_block_is_skipped_for_unknown_container_version() {
    let root = temp_root("sv-unit-image-unknown");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut state = SaveState::new(&root, true);
    state.set_container_version(0x0555);
    let image = yu_vm::event::CapturedImage {
        width: 2,
        height: 2,
        rgba: vec![0x22; 16],
    };
    state.reserve_image(3, &image).expect("reserve");
    state
        .reserve(1, VarRef::new(VarSpace::At, 2264), &int_snapshot(&[7], &[1]))
        .expect("reserve int");
    state.flush("thumb-unknown.sd").expect("flush");
    let bytes = std::fs::read(root.join("thumb-unknown.sd")).unwrap();
    let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"thumb-unknown.sd").unwrap();
    assert!(save.entry(1).is_some(), "variable blocks must still be written");
    assert!(
        save.entry(3).is_none(),
        "image blocks with unknown layouts must be skipped"
    );
    assert!(
        state.take_diags().iter().any(|d| d.code == code::IMAGE_LAYOUT),
        "skipping an image block must log sv.image.layout"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn official_0479_thumbnail_honours_descriptor_wh_offset() {
    let Some(dir) = std::env::var_os("YURIS_SAMPLE_SAVE0479") else {
        println!("SKIP[yssd] YURIS_SAMPLE_SAVE0479 not set (official 0.479 save sample directory)");
        return;
    };
    let path = PathBuf::from(dir).join("save00001.sd");
    let bytes = std::fs::read(&path)
        .unwrap_or_else(|e| panic!("official 0.479 save00001.sd unreadable ({e}): {}", path.display()));
    let root = temp_root("sv-official-thumb-0479");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("save00001.sd"), &bytes).unwrap();
    let mut state = SaveState::new(&root, false);
    let image = state.load_image("save00001.sd", 3).expect("DNO3");

    assert!(image.width > 0 && image.height > 0);
    assert_eq!(image.rgba.len(), (image.width * image.height * 4) as usize);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn confined_path_accepts_cp932_projected_root() {
    let abs = std::env::current_dir()
        .expect("cwd")
        .join("target/tmp/v555-2-测试/save");
    let state = SaveState::new(abs.clone(), false);
    let visible = script_visible_root(&abs);
    assert_ne!(
        visible, abs,
        "test precondition: the root must contain Chinese unrepresentable in CP932"
    );
    let child = visible.join("save30001.sd");
    let got = state
        .confined_path(&child.to_string_lossy())
        .expect("script-visible projected prefixes must pass");
    assert_eq!(got, abs.join("save30001.sd"), "must map back to the real root for I/O");

    let parent = visible.parent().expect("the projected root has a parent directory");
    assert!(
        state.confined_path(&parent.to_string_lossy()).is_err(),
        "the parent of the projected root must be rejected"
    );
}

#[test]
fn confined_path_rejects_save_root_ancestor() {
    let abs = std::env::current_dir()
        .expect("cwd")
        .join("target/tmp/sv-confine-a/b/save");
    let state = SaveState::new(abs.clone(), false);
    let root = state.root.clone();
    assert!(root.is_absolute(), "test precondition: the save root must be absolute");
    let parent = root
        .parent()
        .expect("the save root has a parent directory")
        .to_path_buf();

    state
        .confined_path(&root.to_string_lossy())
        .expect("the save root itself must pass");

    let child = root.join("save30001.sd");
    state
        .confined_path(&child.to_string_lossy())
        .expect("below the save root must pass");

    let err = state
        .confined_path(&parent.to_string_lossy())
        .expect_err("ancestors of the save root must be rejected");
    assert_eq!(err.code, code::PATH_ESCAPE, "ancestors must report PATH_ESCAPE");
}

#[test]
fn mem_99999_pack_matches_official_layout() {
    let root = std::path::PathBuf::from("target/tmp/sv-mem-pack-unit");
    let _ = std::fs::remove_dir_all(&root);
    let mut state = SaveState::new(&root, false);
    state.set_container_version(0x1e0);
    state.set_block_codec(yu_format::save::yssd::BlockCodec::Zlib);
    let snap = |vals: &[i64], dims: &[u32]| VarSnapshot {
        ty: ElemType::Int,
        dims: dims.to_vec(),
        data: vals.iter().map(|&v| Value::Int(v)).collect(),
    };

    state
        .reserve(7, VarRef::new(VarSpace::At, 0x0a43), &snap(&[11], &[]))
        .expect("reserve slot0");
    state.save_mem(0).expect("save slot0");
    state
        .reserve(7, VarRef::new(VarSpace::At, 0x0a43), &snap(&[33, 44], &[2]))
        .expect("reserve slot499");
    state.save_mem(499).expect("save slot499");

    state.pack_mem().expect("pack");
    let packed = state.packed_mem().expect("packed buffer");
    assert_eq!(&packed[0..4], &[0, 1, 0, 0], "header magic/version");
    let packed_total = u32::from_le_bytes(packed[4..8].try_into().unwrap());
    let unpacked_total = u32::from_le_bytes(packed[8..12].try_into().unwrap());
    assert_eq!(
        usize::try_from(packed_total).unwrap(),
        packed.len() - 12,
        "packed_total = actual entry region length"
    );

    let mut cursor = 12usize;
    let mut sum_packed = 0u64;
    let mut sum_unpacked = 0u64;
    for slot in 0..500u32 {
        let raw_len = u32::from_le_bytes(packed[cursor..cursor + 4].try_into().unwrap());
        cursor += 4;
        let comp_len = u32::from_le_bytes(packed[cursor..cursor + 4].try_into().unwrap());
        cursor += 4;
        sum_unpacked += 8 + u64::from(raw_len);
        sum_packed += 8 + u64::from(comp_len);
        if raw_len == 0 {
            assert_eq!(comp_len, 0, "empty slot {slot} must have compressed length 0");
            continue;
        }
        let comp = &packed[cursor..cursor + usize::try_from(comp_len).unwrap()];
        cursor += comp.len();
        let raw = yu_format::save::yssd::zlib_decompress(comp, raw_len, b"mem-pack", slot).expect("zlib payload");
        assert_eq!(
            &raw,
            state.mem_slot(slot).expect("saved slot"),
            "slot {slot} must unpack to the SAVE[MEM] container"
        );
    }
    assert_eq!(cursor, packed.len(), "the entry region must be exactly consumed");
    assert_eq!(u64::from(packed_total), sum_packed);
    assert_eq!(u64::from(unpacked_total), sum_unpacked);
    assert!(
        packed_total < unpacked_total,
        "zlib compression must be smaller than the original"
    );
}

#[test]
fn mem_save_accepts_dno_zero() {
    let root = std::path::PathBuf::from("target/tmp/sv-mem-dno0");
    let mut state = SaveState::new(&root, false);
    let snap = VarSnapshot {
        ty: ElemType::Int,
        dims: Vec::new(),
        data: vec![Value::Int(7)],
    };
    state
        .reserve(0, VarRef::new(VarSpace::At, 0x0a43), &snap)
        .expect("MEM DNO=0 must be accepted");
}
