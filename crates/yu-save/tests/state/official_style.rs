use std::path::PathBuf;

use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_save::error::code;
use yu_save::state::SaveState;

use crate::support::int_snapshot;
use crate::support::temp_root;

#[test]
fn refresh_slots_reads_474_containers() {
    let root = temp_root("sv-slots-474");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    let mut writer = yu_format::save::yssd::YssdWriter::new();
    let payload = yu_format::save::yssd::YssdValue {
        ty: yu_format::save::yssd::YssdValueType::Int,
        dims: Vec::new(),
        data: 42i64.to_le_bytes().to_vec(),
    };
    writer.set_block(
        1,
        yu_format::save::yssd::encode_block_body(0, 1, 0, &payload.to_bytes()),
    );
    std::fs::write(root.join("save00001.sd"), writer.build()).unwrap();

    let mut state = SaveState::new(&root, true);
    state.refresh_slots();
    let slots: Vec<_> = state.slots().collect();
    assert_eq!(slots.len(), 1);
    assert_eq!(slots[0].blocks, 1);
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
fn flushing_over_wrong_container_version_is_refused() {
    let root = temp_root("sv-wrong-version-existing");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut wrong = Vec::new();
    wrong.extend_from_slice(b"YSSD");
    wrong.extend_from_slice(&0x1e0u32.to_le_bytes());
    wrong.extend_from_slice(&0u32.to_le_bytes());
    wrong.extend_from_slice(&0x400u32.to_le_bytes());
    wrong.resize(0x10 + 0x400 * 4, 0);
    std::fs::write(root.join("save00009.sd"), &wrong).unwrap();

    let mut state = SaveState::new(&root, true);
    state
        .reserve(1, VarRef::new(VarSpace::At, 1), &int_snapshot(&[7], &[]))
        .unwrap();
    let err = state.flush("save00009.sd").expect_err("wrong version refused");
    assert_eq!(err.code, code::CONTAINER);
    assert_eq!(std::fs::read(root.join("save00009.sd")).unwrap(), wrong);
}
