use yu_format::ystl::*;

fn header(count: u32) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(b"YSTL");
    buf.extend_from_slice(&474u32.to_le_bytes());
    buf.extend_from_slice(&count.to_le_bytes());
    buf
}

#[test]
fn old16_layout_parses_v474_shape() {
    let mut buf = header(2);
    for (idx, name, var, label) in [
        (
            0u32,
            &b"data\\script\\advlib\\adv.yst"[..],
            0x7bu32,
            0x63u32,
        ),
        (
            1,
            &b"data\\script\\advlib\\global.txt"[..],
            u32::MAX,
            u32::MAX,
        ),
    ] {
        buf.extend_from_slice(&idx.to_le_bytes());
        buf.extend_from_slice(&(name.len() as u32).to_le_bytes());
        buf.extend_from_slice(name);
        buf.extend_from_slice(&0x01cd31e9u32.to_le_bytes());

        buf.extend_from_slice(&0xeef37accu32.to_le_bytes());

        buf.extend_from_slice(&var.to_le_bytes());
        buf.extend_from_slice(&label.to_le_bytes());
    }

    let list = ScriptList::parse(&buf, b"v474/yst_list.ybn").unwrap();
    assert_eq!(list.layout, YstlLayout::Old16);
    assert_eq!(list.entries.len(), 2);
    assert_eq!(list.entries[0].name, b"data\\script\\advlib\\adv.yst");
    assert_eq!(list.entries[0].var_count, 0x7b);
    assert_eq!(list.entries[0].label_count, 0x63);
    assert_eq!(
        list.entries[0].text_count, 0,
        "Old16 has no text_count field"
    );
    assert!(!list.entries[1].has_script());
}

#[test]
fn new20_layout_still_parses() {
    let mut buf = header(1);
    let name = b"data\\script\\eris\\es_button.yst";
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&(name.len() as u32).to_le_bytes());
    buf.extend_from_slice(name);
    buf.extend_from_slice(&0x01dd5faeu32.to_le_bytes());
    buf.extend_from_slice(&0xdcd1564cu32.to_le_bytes());
    buf.extend_from_slice(&0x1cau32.to_le_bytes());
    buf.extend_from_slice(&0x88u32.to_le_bytes());
    buf.extend_from_slice(&7u32.to_le_bytes());

    let list = ScriptList::parse(&buf, b"v495/yst_list.ybn").unwrap();
    assert_eq!(list.layout, YstlLayout::New20);
    assert_eq!(list.entries[0].text_count, 7);
}
