use yu_model::event::CapturedImage;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_save::state::SaveState;

use crate::support::int_snapshot;
use crate::support::temp_root;

#[test]
fn image_block_roundtrips_through_container_with_474_offsets() {
    let root = temp_root("sv-thumb-474");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut state = SaveState::new(&root, true);

    let image = CapturedImage {
        width: 137,
        height: 102,
        rgba: (0..137 * 102 * 4).map(|i| (i % 251) as u8).collect(),
    };
    state.reserve_image(3, &image).expect("reserve image");
    state.flush("thumb474.sd").expect("flush");

    let bytes = std::fs::read(root.join("thumb474.sd")).unwrap();
    let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"thumb474.sd").unwrap();
    let entry = save.entry(3).expect("dno 3");
    assert_eq!(entry.btype, 1);
    assert_eq!(entry.strict, 1);
    assert_eq!(entry.var_id, 0);
    let raw = entry.decompress(b"thumb474.sd").unwrap();
    assert_eq!(&raw[..4], &0x600u32.to_le_bytes());
    assert_eq!(u32::from_le_bytes(raw[8 + 0x78..8 + 0x7c].try_into().unwrap()), 137);
    assert_eq!(u32::from_le_bytes(raw[8 + 0x7c..8 + 0x80].try_into().unwrap()), 102);

    assert_eq!(state.load_image("thumb474.sd", 3).unwrap(), image);
}

#[test]
fn image_block_rejects_invalid_shapes() {
    let root = temp_root("sv-thumb-bad-shape");
    let mut state = SaveState::new(&root, false);
    let bad = CapturedImage {
        width: 4,
        height: 4,
        rgba: vec![0; 12],
    };
    assert!(state.reserve_image(3, &bad).is_err());
}

#[test]
fn variable_and_image_blocks_can_coexist_in_one_container() {
    let root = temp_root("sv-mixed-blocks");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut state = SaveState::new(&root, true);
    let image = CapturedImage {
        width: 4,
        height: 3,
        rgba: vec![128u8; 48],
    };
    state
        .reserve(1, VarRef::new(VarSpace::At, 5), &int_snapshot(&[42], &[]))
        .unwrap();
    state.reserve_image(2, &image).unwrap();
    state.flush("save00005.sd").unwrap();

    assert_eq!(state.load_var("save00005.sd", 1).unwrap().data.len(), 1);
    assert_eq!(state.load_image("save00005.sd", 2).unwrap(), image);
    assert!(state.load_var("save00005.sd", 2).is_err());
    assert!(state.load_image("save00005.sd", 1).is_err());
}
