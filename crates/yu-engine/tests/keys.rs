#![allow(clippy::unwrap_used)]

use yu_engine::keys::KeySource;
use yu_engine::keys::Sample;
use yu_engine::keys::ScriptKey;
use yu_engine::keys::editor_vote_key;
use yu_engine::keys::rx_yuris_key;
use yu_engine::keys::scan_one_exe;
use yu_engine::keys::validate_key;
use yu_format::key::DEFAULT_KEY_BYTES;
use yu_format::key::crc32;

#[test]
fn script_key_parse_hex_accepts_all_documented_forms() {
    let expected = [0xd3, 0x6f, 0xac, 0x96];
    for value in [
        "D36FAC96",
        "d36fac96",
        "0xD36FAC96",
        "0xd36fac96",
        "D3 6F AC 96",
        "D3_6F_AC_96",
        "0xD3:6F:AC:96",
    ] {
        assert_eq!(ScriptKey::parse_hex(value), Ok(expected), "`{value}`");
    }
}

#[test]
fn script_key_parse_hex_rejects_wrong_forms() {
    for value in ["", "D36FAC9", "D36FAC960", "zzzzzzzz", "0x"] {
        let error = ScriptKey::parse_hex(value).unwrap_err();
        assert!(error.contains("8 hex digits"), "`{value}`: {error}");
    }
}

fn synthetic_script(key: [u8; 4]) -> Vec<u8> {
    fn xor(bytes: &[u8], key: [u8; 4]) -> Vec<u8> {
        bytes.iter().enumerate().map(|(i, b)| b ^ key[i & 3]).collect()
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"YSTB");
    out.extend_from_slice(&474u32.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());

    out.extend_from_slice(&4u32.to_le_bytes());

    out.extend_from_slice(&12u32.to_le_bytes());

    out.extend_from_slice(&12u32.to_le_bytes());

    out.extend_from_slice(&4u32.to_le_bytes());

    out.extend_from_slice(&0u32.to_le_bytes());

    out.extend_from_slice(&xor(&[96, 1, 0, 0], key));

    out.extend_from_slice(&xor(&[0, 0, 0, 0, 12, 0, 0, 0, 0, 0, 0, 0], key));

    out.extend_from_slice(&xor(&[0u8; 12], key));

    out.extend_from_slice(&xor(&[1, 0, 0, 0], key));
    out
}

fn sample(key: [u8; 4]) -> Sample {
    Sample {
        data: synthetic_script(key),
        version: 474,
    }
}

#[test]
fn rx_yuris_reads_first_window_offset() {
    let key = [0x43, 0x2f, 0x06, 0xb0];
    let samples = vec![sample(key)];
    assert_eq!(rx_yuris_key(&samples), Some(key));
    assert!(validate_key(key, &samples, Some(119)));
}

#[test]
fn editor_vote_recovers_key() {
    let key = [0x11, 0x22, 0x33, 0x44];
    let samples = vec![sample(key)];
    assert_eq!(editor_vote_key(&samples), Some(key));
}

#[test]
fn wrong_key_fails_self_check() {
    let samples = vec![sample([0x43, 0x2f, 0x06, 0xb0])];
    assert!(!validate_key(DEFAULT_KEY_BYTES, &samples, Some(119)));
}

#[test]
fn exe_scan_finds_crc32_of_string() {
    let text = b"ClockupDl";
    let key = crc32(text).to_be_bytes();
    let samples = vec![sample(key)];

    let dir = std::env::var_os("YURIS_TEST_TMP").map_or_else(
        || std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp"),
        std::path::PathBuf::from,
    );
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join(format!(
        "fake-key-{}-{}.exe",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::write(&exe, b"\x00\x01\x02ClockupDl\x00Yu-ris\x00").unwrap();
    let found = scan_one_exe(&exe, &samples, Some(119)).expect("the exe scan should hit");
    assert_eq!(found.bytes, key);
    assert!(matches!(found.source, KeySource::ExeScan { .. }));
    std::fs::remove_file(&exe).ok();
}
