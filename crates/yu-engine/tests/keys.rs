use yu_engine::keys::*;
use yu_format::key::{crc32, DEFAULT_KEY_BYTES};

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
        bytes
            .iter()
            .enumerate()
            .map(|(i, b)| b ^ key[i & 3])
            .collect()
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"YSTB");
    out.extend_from_slice(&495u32.to_le_bytes());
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
        version: 495,
    }
}

fn v2_table(version: u32) -> yu_format::yscm::CommandTable {
    use yu_format::yscm::Command;
    let cmd = |name: &str| Command {
        name: name.into(),
        argc: 0,
        args: Vec::new(),
    };
    yu_format::yscm::CommandTable {
        version,
        commands: vec![cmd("RETURNCODE"), cmd("IF"), cmd("GO")],
        messages: Vec::new(),
        key_table: Box::new([0u8; 256]),
    }
}

fn synthetic_v2(key: [u8; 4], version: u32) -> Vec<u8> {
    let xor = |bytes: &[u8]| {
        bytes
            .iter()
            .enumerate()
            .map(|(i, b)| b ^ key[i & 3])
            .collect::<Vec<u8>>()
    };
    let if_at = 10u32;
    let go_at = if_at + 6 + 36;
    let mut code = Vec::new();

    code.extend_from_slice(&[0, 1, 7, 0, 0, 0]);
    code.extend_from_slice(&1u32.to_le_bytes());

    code.extend_from_slice(&[1, 3, 8, 0, 0, 0]);
    let window = |id: u16, typ: u8, size: u32| {
        let mut w = [0u8; 12];
        w[0..2].copy_from_slice(&id.to_le_bytes());
        w[2] = typ;
        w[4..8].copy_from_slice(&size.to_le_bytes());
        w
    };
    code.extend_from_slice(&window(0, 1, 4));
    code.extend_from_slice(&window(1, 0, go_at));
    code.extend_from_slice(&window(2, 0, go_at));

    code.extend_from_slice(&[2, 0, 9, 0, 0, 0]);
    assert_eq!(code.len() as u32, go_at + 6);
    let expr = [0x42, 1, 0, 1];

    let mut out = Vec::new();
    out.extend_from_slice(b"YSTB");
    out.extend_from_slice(&version.to_le_bytes());
    out.extend_from_slice(&(code.len() as u32).to_le_bytes());
    out.extend_from_slice(&(expr.len() as u32).to_le_bytes());
    out.extend_from_slice(&(0x20 + code.len() as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 12]);
    out.extend_from_slice(&xor(&code));
    out.extend_from_slice(&xor(&expr));
    out
}

#[test]
fn v2_probe_recovers_legacy_key() {
    let key = [0x07, 0xb4, 0x02, 0x4a];
    let table = v2_table(292);
    let samples = vec![Sample {
        data: synthetic_v2(key, 292),
        version: 292,
    }];
    let found = resolve_v2_key(&samples, &table).expect("V2 bootstrap should hit the old key");
    assert_eq!(found.bytes, key);
    assert!(matches!(found.source, KeySource::V2Probe { .. }));
}

#[test]
fn v2_probe_recovers_default_key() {
    let table = v2_table(292);
    let samples = vec![Sample {
        data: synthetic_v2(DEFAULT_KEY_BYTES, 292),
        version: 292,
    }];
    let found = resolve_v2_key(&samples, &table).expect("V2 bootstrap should hit the default key");
    assert_eq!(found.bytes, DEFAULT_KEY_BYTES);
}

#[test]
fn v2_probe_rejects_unknown_key() {
    let table = v2_table(292);
    let samples = vec![Sample {
        data: synthetic_v2([0x11, 0x22, 0x33, 0x44], 292),
        version: 292,
    }];
    let error = resolve_v2_key(&samples, &table).unwrap_err();
    assert!(
        error.to_string().contains("V2 key bootstrap failed"),
        "{}",
        error
    );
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

    let dir = std::env::var_os("YURIS_TEST_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp")
        });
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
