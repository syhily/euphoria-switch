use yu_format::Codec;
use yu_vfs::DataSource;
use yu_vfs::LookupKey;
use yu_vfs::ypf::ENTRY_META_LEN;
use yu_vfs::ypf::HEADER_LEN;
use yu_vfs::ypf::NAME_LEN_TABLE;
use yu_vfs::ypf::YpfSource;
use yu_vfs::ypf::adler32;
use yu_vfs::ypf::crc32;
use yu_vfs::ypf::name_len_code;
use yu_vfs::ypf::name_len_from_code;
use yu_vfs::ypf::parse_index;

#[test]
fn name_len_table_is_an_involution() {
    for i in 0..256u16 {
        let b = i as u8;
        let mapped = NAME_LEN_TABLE[b as usize];
        assert_eq!(NAME_LEN_TABLE[mapped as usize], b);
    }
    assert_eq!(NAME_LEN_TABLE[0x12], 0x12);
    assert_eq!(NAME_LEN_TABLE[3], 0x48);
    assert_eq!(NAME_LEN_TABLE[0x48], 3);
}

#[test]
fn known_len_encodes_roundtrip() {
    for len in 0u16..=255 {
        let len = len as u8;
        let len_enc = name_len_code(len);
        assert_eq!(name_len_from_code(len_enc), len);
    }
}

#[test]
fn crc32_matches_official_pack_values() {
    assert_eq!(crc32(br"bg\dot_sq_4.png"), 0x0077_293d);
    assert_eq!(crc32(br"bg\wipeopen\openwipe23.png"), 0x0226_476e);
    assert_eq!(crc32(br"bg\ef1\bg_kaisou_wh_waku.png"), 0x00ae_2b24);
}

#[test]
fn adler32_matches_reference_values() {
    assert_eq!(adler32(b""), 1);
    assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
}

fn single_entry_record(name: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut rec = Vec::new();
    rec.extend_from_slice(&crc32(name).to_le_bytes());
    rec.push(name_len_code(name.len() as u8));
    rec.extend(name.iter().map(|b| !*b));
    rec.push(0);
    rec.push(0);
    rec.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    rec.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    rec.extend_from_slice(&((HEADER_LEN + 5 + name.len() + ENTRY_META_LEN) as u32).to_le_bytes());
    rec.extend_from_slice(&adler32(payload).to_le_bytes());
    rec
}

#[test]
fn parse_index_reads_meta18_crc32_entries() {
    let name = br"ysbin\test.ybn";
    let rec = single_entry_record(name, b"abc");
    assert_eq!(rec.len(), 5 + name.len() + ENTRY_META_LEN);
    let data_start = HEADER_LEN + rec.len();
    let parsed = parse_index(&rec, 1, data_start as u32, (data_start + 3) as u64, false);
    assert!(parsed.full(), "{}", parsed.reject_detail());
    assert_eq!(parsed.entries[0].name, name);
    assert_eq!(parsed.name_hash_matches, 1);
}

#[test]
fn parse_index_rejects_wrong_hash_or_truncation() {
    let name = b"abc.ybn";
    let mut rec = single_entry_record(name, b"xyz");
    let data_start = HEADER_LEN + rec.len();
    rec[0] ^= 0xff;
    let parsed = parse_index(&rec, 1, data_start as u32, (data_start + 3) as u64, false);
    assert!(!parsed.full());
    assert_eq!(parsed.name_hash_matches, 0);

    let parsed = parse_index(
        &rec[..rec.len() - 4],
        1,
        data_start as u32,
        (data_start + 3) as u64,
        false,
    );
    assert!(parsed.reject.is_some());
}

#[test]
fn ypf_source_opens_474_pack_and_verifies_hashes() {
    let pack = crate::build_pack_474(&[(br"bg\a.png", b"alpha"), (br"bg\b.png", b"beta")]);
    let dir = std::env::temp_dir().join(format!("yu-ypf-474-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("bn.ypf");
    std::fs::write(&path, &pack).unwrap();
    let src = YpfSource::open(&path, Codec::Cp932).expect("open 474 pack");
    assert_eq!(src.header().version, 474);
    assert_eq!(src.stats().parsed_entries, 2);
    assert_eq!(src.entries()[0].payload_hash, adler32(b"alpha"));
    assert_eq!(
        src.open(&LookupKey::new(br"bg\b.png", Codec::Cp932).unwrap()).unwrap(),
        b"beta"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
