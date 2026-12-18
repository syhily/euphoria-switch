use yu_engine::engine::{detect_save_container_version, first_version_cmp};

#[test]
fn version_cmp_reads_register_immediate() {
    assert_eq!(
        first_version_cmp(&[0x81, 0xfa, 0xe0, 0x01, 0x00, 0x00]),
        Some(0x1e0)
    );
    assert_eq!(
        first_version_cmp(&[0x81, 0xf9, 0x38, 0x01, 0x00, 0x00]),
        Some(0x138)
    );

    assert_eq!(
        first_version_cmp(&[0x3d, 0xc0, 0x00, 0x00, 0x00]),
        Some(0x0c0)
    );

    assert_eq!(
        first_version_cmp(&[0x81, 0xfa, 0x00, 0x00, 0x00, 0x00]),
        None
    );
    assert_eq!(
        first_version_cmp(&[0x81, 0xfa, 0x59, 0x53, 0x53, 0x44]),
        None
    );
}

#[test]
fn detect_skips_exe_without_pattern() {
    let root = yu_engine::engine::tests_support_temp_root("sv-probe-empty");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("dummy.exe"), b"not a pe").unwrap();
    assert_eq!(detect_save_container_version(&root), None);
    let _ = std::fs::remove_dir_all(&root);
}

fn synthetic_exe(version: u32, len: usize) -> Vec<u8> {
    let mut bytes = vec![0x90u8; len.max(64)];
    bytes[8..14].copy_from_slice(&[0x81, 0xfa, b'Y', b'S', b'S', b'D']);
    bytes[14] = 0x81;
    bytes[15] = 0xfa;
    bytes[16..20].copy_from_slice(&version.to_le_bytes());
    bytes
}

#[test]
fn detect_skips_installer_exe() {
    let root = yu_engine::engine::tests_support_temp_root("sv-probe-installer");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("inst.exe"), synthetic_exe(0x0c0, 4096)).unwrap();
    std::fs::write(root.join("game.exe"), synthetic_exe(0x138, 2048)).unwrap();
    assert_eq!(detect_save_container_version(&root), Some(0x138));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn detect_reads_official_0495_constant() {
    let Some(sdk) = std::env::var_os("YURIS_SAMPLE_SDK0495") else {
        eprintln!(
            "skip: YURIS_SAMPLE_SDK0495 not set (no official SDK sample; skipping explicitly)"
        );
        return;
    };
    let sdk = std::path::PathBuf::from(&sdk);
    let dir = [sdk.clone(), sdk.join("システム")]
        .into_iter()
        .find(|dir| dir.join("yu-ris.exe").is_file())
        .unwrap_or_else(|| panic!("the official yu-ris.exe is unreadable: {}", sdk.display()));
    assert_eq!(detect_save_container_version(&dir), Some(0x1e0));
}
