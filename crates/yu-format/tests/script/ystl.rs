use yu_format::script::ystl::ScriptList;

fn header(count: u32) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(b"YSTL");
    buf.extend_from_slice(&474u32.to_le_bytes());
    buf.extend_from_slice(&count.to_le_bytes());
    buf
}

fn push_entry(buf: &mut Vec<u8>, idx: u32, name: &[u8], file_time: u64, var: u32, label: u32, text: u32) {
    buf.extend_from_slice(&idx.to_le_bytes());
    buf.extend_from_slice(&(name.len() as u32).to_le_bytes());
    buf.extend_from_slice(name);
    buf.extend_from_slice(&file_time.to_le_bytes());
    buf.extend_from_slice(&var.to_le_bytes());
    buf.extend_from_slice(&label.to_le_bytes());
    buf.extend_from_slice(&text.to_le_bytes());
}

#[test]
fn ystl_474_layout_parses_text_count_and_rejects_non_474_version() {
    let mut buf = header(2);
    push_entry(
        &mut buf,
        0,
        b"data\\script\\advlib\\adv.yst",
        0x01cd31e9eef37acc,
        0x7b,
        0x63,
        0x1234,
    );
    push_entry(
        &mut buf,
        1,
        b"data\\script\\advlib\\global.txt",
        0x11,
        u32::MAX,
        u32::MAX,
        u32::MAX,
    );

    let list = ScriptList::parse(&buf, b"v474/yst_list.ybn").unwrap();
    assert_eq!(list.version, 474);
    assert_eq!(list.entries.len(), 2);
    assert_eq!(list.entries[0].name, b"data\\script\\advlib\\adv.yst");
    assert_eq!(list.entries[0].var_count, 0x7b);
    assert_eq!(list.entries[0].label_count, 0x63);
    assert_eq!(list.entries[0].text_count, 0x1234);
    assert!(!list.entries[1].has_script());

    let mut bad_version = buf.clone();
    bad_version[4..8].copy_from_slice(&495u32.to_le_bytes());
    assert_eq!(
        ScriptList::parse(&bad_version, b"v495/yst_list.ybn").unwrap_err().code,
        yu_format::code::VERSION
    );
}
