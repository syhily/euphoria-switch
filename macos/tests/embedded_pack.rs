#![cfg(target_os = "macos")]
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::PathBuf;

use euphoria_macos::embedded_pack::pack_section_range_from_file;
use euphoria_macos::embedded_pack::read_pack_range_from_file;
use euphoria_macos::embedded_pack::read_shared_pack_range;

fn temp_base(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("euphoria-macos-pack-{tag}-{}-{nanos}", std::process::id()))
}

fn macho_with_section(cputype: u32, payload: &[u8], rel_offset: u32) -> Vec<u8> {
    let header_size = 32 + 72 + 80;
    let mut buf = vec![0u8; header_size];
    buf[0..4].copy_from_slice(&0xfeedfacfu32.to_le_bytes());
    buf[4..8].copy_from_slice(&cputype.to_le_bytes());
    buf[16..20].copy_from_slice(&1u32.to_le_bytes());
    buf[20..24].copy_from_slice(&(72u32 + 80).to_le_bytes());

    let lc = 32;
    buf[lc..lc + 4].copy_from_slice(&0x19u32.to_le_bytes());
    buf[lc + 4..lc + 8].copy_from_slice(&(72u32 + 80).to_le_bytes());
    buf[lc + 64..lc + 68].copy_from_slice(&1u32.to_le_bytes());

    let sect = lc + 72;
    let name = b"__yulocal";
    buf[sect..sect + name.len()].copy_from_slice(name);
    let seg = b"__DATA_CONST";
    buf[sect + 16..sect + 16 + seg.len()].copy_from_slice(seg);
    buf[sect + 40..sect + 48].copy_from_slice(&(payload.len() as u64).to_le_bytes());
    buf[sect + 48..sect + 52].copy_from_slice(&rel_offset.to_le_bytes());

    if (rel_offset as usize) > buf.len() {
        buf.resize(rel_offset as usize, 0);
    }
    buf.resize(buf.len().max(rel_offset as usize + payload.len()), 0);
    buf[rel_offset as usize..rel_offset as usize + payload.len()].copy_from_slice(payload);
    buf
}

fn fat_binary(slices: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let align: u32 = 16384;
    let header_len = 8 + 20 * slices.len();
    let mut offset = header_len.div_ceil(align as usize) * align as usize;
    let mut table = Vec::new();
    let mut bodies = Vec::new();
    let mut cursor = offset as u64;
    for (cputype, body) in slices {
        table.extend_from_slice(&cputype.to_be_bytes());
        table.extend_from_slice(&0u32.to_be_bytes());
        table.extend_from_slice(&(cursor as u32).to_be_bytes());
        table.extend_from_slice(&(body.len() as u32).to_be_bytes());
        table.extend_from_slice(&14u32.to_be_bytes());
        let padded = body.len().div_ceil(align as usize) * align as usize;
        let mut padded_body = body.clone();
        padded_body.resize(padded, 0);
        bodies.extend_from_slice(&padded_body);
        cursor += padded as u64;
    }
    offset = offset.max(header_len);
    let mut out = Vec::new();
    out.extend_from_slice(&0xcafebabeu32.to_be_bytes());
    out.extend_from_slice(&(slices.len() as u32).to_be_bytes());
    out.extend_from_slice(&table);
    out.resize(offset, 0);
    out.extend_from_slice(&bodies);
    out
}

#[test]
fn locates_pack_in_arm64_slice_of_fat_binary() {
    let base = temp_base("fat32");
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();

    let payload = b"shared-localization-pack-payload";
    let x86 = macho_with_section(0x0100_0007, b"", 8192);
    let arm = macho_with_section(0x0100_000c, payload, 8192);
    let fat = fat_binary(&[(0x0100_0007, x86), (0x0100_000c, arm)]);
    let path = base.join("fat.bin");
    fs::write(&path, &fat).unwrap();

    let (_, size) = pack_section_range_from_file(&path).unwrap();
    assert_eq!(size, payload.len() as u64);
    assert_eq!(
        read_pack_range_from_file(&path, 0, payload.len()).unwrap(),
        payload.as_slice()
    );
    assert_eq!(read_pack_range_from_file(&path, 7, 10).unwrap(), payload[7..17]);
    assert!(read_pack_range_from_file(&path, 0, payload.len() + 1).is_err());

    fs::remove_dir_all(&base).unwrap();
}

#[test]
fn locates_pack_in_fat64_binary() {
    let base = temp_base("fat64");
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();

    let payload = b"fat64-shared-pack";
    let x86 = macho_with_section(0x0100_0007, b"", 8192);
    let arm = macho_with_section(0x0100_000c, payload, 8192);
    let header_len = 8 + 32 * 2;
    let arm_offset = 32768usize;
    let mut fat = vec![0u8; arm_offset + arm.len()];
    fat[0..4].copy_from_slice(&0xcafebabfu32.to_be_bytes());
    fat[4..8].copy_from_slice(&2u32.to_be_bytes());
    let _ = header_len;
    fat[8..12].copy_from_slice(&0x0100_0007u32.to_be_bytes());
    fat[16..20].copy_from_slice(&16384u32.to_be_bytes());
    fat[20..28].copy_from_slice(&(x86.len() as u64).to_be_bytes());
    fat[40..44].copy_from_slice(&0x0100_000cu32.to_be_bytes());
    fat[48..56].copy_from_slice(&(arm_offset as u64).to_be_bytes());
    fat[56..64].copy_from_slice(&(arm.len() as u64).to_be_bytes());
    fat[arm_offset..arm_offset + arm.len()].copy_from_slice(&arm);

    let path = base.join("fat64.bin");
    fs::write(&path, &fat).unwrap();
    assert_eq!(
        read_pack_range_from_file(&path, 1, payload.len() - 2).unwrap(),
        payload[1..payload.len() - 1]
    );

    fs::remove_dir_all(&base).unwrap();
}

#[test]
fn locates_pack_in_thin_macho() {
    let base = temp_base("thin");
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();

    let payload = b"thin-macho-pack";
    let thin = macho_with_section(0x0100_000c, payload, 1024);
    let path = base.join("thin.bin");
    fs::write(&path, &thin).unwrap();

    let (offset, size) = pack_section_range_from_file(&path).unwrap();
    assert_eq!(offset, 1024);
    assert_eq!(size, payload.len() as u64);
    assert_eq!(read_pack_range_from_file(&path, 5, 6).unwrap(), payload[5..11]);

    fs::remove_dir_all(&base).unwrap();
}

#[test]
fn current_test_executable_reads_own_embedded_pack() {
    let exe = std::env::current_exe().unwrap();
    let (_, size) = pack_section_range_from_file(&exe).unwrap();
    assert!(size > 0, "test executable should embed the localization pack");

    let first_16 = read_pack_range_from_file(&exe, 0, 16).unwrap();
    let via_shared = read_shared_pack_range(0, 16).unwrap();
    assert_eq!(first_16, via_shared);
    assert!(size > 1024 * 1024, "embedded pack should contain bundled fonts: {size}");
}
