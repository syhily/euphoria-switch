#![allow(clippy::unwrap_used)]

use yu_engine::math3d_scale::detect_in_exe;

fn synthetic(refs: usize, with_constant: bool) -> Vec<u8> {
    const RAW_PTR: usize = 0x200;
    const RAW_SIZE: usize = 0x200;
    const SEC_VA: u32 = 0x1000;
    const IMAGE_BASE: u32 = 0x400000;
    let mut b = vec![0u8; RAW_PTR + RAW_SIZE];
    b[0..2].copy_from_slice(b"MZ");
    b[0x3c..0x40].copy_from_slice(&0x40u32.to_le_bytes());
    b[0x40..0x44].copy_from_slice(b"PE\0\0");
    b[0x44..0x46].copy_from_slice(&0x014cu16.to_le_bytes());

    b[0x46..0x48].copy_from_slice(&1u16.to_le_bytes());

    b[0x54..0x56].copy_from_slice(&224u16.to_le_bytes());

    let opt = 0x58;
    b[opt..opt + 2].copy_from_slice(&0x10bu16.to_le_bytes());
    b[opt + 28..opt + 32].copy_from_slice(&IMAGE_BASE.to_le_bytes());
    let sec = opt + 224;
    b[sec + 12..sec + 16].copy_from_slice(&SEC_VA.to_le_bytes());
    b[sec + 16..sec + 20].copy_from_slice(&(RAW_SIZE as u32).to_le_bytes());
    b[sec + 20..sec + 24].copy_from_slice(&(RAW_PTR as u32).to_le_bytes());
    let data = RAW_PTR;
    let const_off = data + 0x10;
    if with_constant {
        b[const_off..const_off + 8].copy_from_slice(&1.28f64.to_le_bytes());
    }
    let va = IMAGE_BASE + SEC_VA + 0x10;
    for i in 0..refs {
        let at = data + 0x100 + i * 4;
        b[at..at + 4].copy_from_slice(&va.to_le_bytes());
    }
    b
}

#[test]
fn fingerprint_matches_unique_constant_with_six_refs() {
    assert_eq!(detect_in_exe(&synthetic(6, true)), Some(1.28));
}

#[test]
fn fingerprint_rejects_wrong_ref_count() {
    assert_eq!(detect_in_exe(&synthetic(5, true)), None);
    assert_eq!(detect_in_exe(&synthetic(7, true)), None);
}

#[test]
fn fingerprint_rejects_missing_constant() {
    assert_eq!(detect_in_exe(&synthetic(6, false)), None);
}
