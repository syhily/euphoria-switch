use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;
use serde_json::json;
use yu_translate::review::layout::addresses;
use yu_translate::review::layout::audit;
use yu_translate::review::layout::split_address;
use yu_translate::review::layout::split_label;

fn write_ypf(path: &Path, entries: &[(&[u8], &[u8])]) {
    let mut index = Vec::new();
    let mut record_starts = Vec::with_capacity(entries.len());
    for (name, _) in entries {
        record_starts.push(index.len());
        index.extend_from_slice(&yu_vfs::ypf::crc32(name).to_le_bytes());
        index.push(yu_vfs::ypf::name_len_code(name.len() as u8));
        index.extend(name.iter().map(|b| !*b));
        index.extend_from_slice(&[0u8; 18]);
    }
    let data_start = 0x20 + index.len();
    let mut data = Vec::new();
    let mut offset = data_start as u64;
    for (i, (_, bytes)) in entries.iter().enumerate() {
        let meta = record_starts[i] + 4 + 1 + entries[i].0.len();
        index[meta + 2..meta + 6].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
        index[meta + 6..meta + 10].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
        index[meta + 10..meta + 14].copy_from_slice(&(offset as u32).to_le_bytes());
        index[meta + 14..meta + 18].copy_from_slice(&yu_vfs::ypf::adler32(bytes).to_le_bytes());
        data.extend_from_slice(bytes);
        offset += bytes.len() as u64;
    }
    let mut out = Vec::with_capacity(data_start + data.len());
    out.extend_from_slice(b"YPF\0");
    out.extend_from_slice(&474u32.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    out.extend_from_slice(&(data_start as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    out.extend_from_slice(&index);
    out.extend_from_slice(&data);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, out).unwrap();
}

#[test]
fn derives_address_forms_from_script_assignments() -> Result<()> {
    let root = std::env::temp_dir().join(format!("yu-layout-addresses-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("localization/translate")).unwrap();
    std::fs::write(
        root.join("localization/translate/metadata.json"),
        r#"{"meta":{"text_pipeline":{"two_part_separator":"／"}}}"#.as_bytes(),
    )?;

    let mut ysc = Vec::new();
    ysc.extend_from_slice(b"YSCM");
    ysc.extend_from_slice(&474u32.to_le_bytes());
    ysc.extend_from_slice(&1u32.to_le_bytes());
    ysc.extend_from_slice(&0u32.to_le_bytes());
    ysc.extend_from_slice(b"LET\0\x00");
    ysc.resize(
        ysc.len() + yu_format::script::yscm::MESSAGE_COUNT + yu_format::script::yscm::KEY_TABLE_BYTES,
        0,
    );

    let target = vec![0x56, 3, 0, 0x56, 1, 0, 0, 0, 0, 0xd0, 0x07, 0];
    assert!((11..=16).contains(&target.len()) && u16::from_le_bytes([target[9], target[10]]) == 2000);
    let mut args_data = Vec::new();
    let mut args_index = Vec::new();
    for payload in [&target, b"RIN".as_slice()] {
        args_index.extend_from_slice(&[0, 0, 0, 0]);
        args_index.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        args_index.extend_from_slice(&(args_data.len() as u32).to_le_bytes());
        args_data.extend_from_slice(payload);
    }
    let segs = yu_format::script::ystb::Segments {
        version: 474,
        count: 1,
        inst: vec![0, 2, 0, 0],
        args_index,
        args_data,
        line_numbers: vec![1, 0, 0, 0],
        tail_word: 0,
        trailing: vec![],
    };
    let code = yu_test_support::encrypt_segments(&segs, 474, &yu_format::key::SCRIPT_KEY);

    write_ypf(
        &root.join("game/pac/bn.ypf"),
        &[(b"ysbin/ysc.ybn", &ysc), (b"ysbin/yst00121.ybn", &code)],
    );

    let translations = BTreeMap::from([("literal:s121:pc0:w1:s0".to_owned(), "凛音／白夜同学".to_owned())]);
    let forms = addresses(&root, &translations)?;
    assert_eq!(forms, vec!["凛音".to_owned(), "白夜同学".to_owned()]);
    assert_eq!(split_address("白夜同学／凛音", "／"), vec!["白夜同学", "凛音"]);
    assert!(addresses(&root, &BTreeMap::new())?.is_empty());

    std::fs::remove_dir_all(&root)?;
    Ok(())
}

#[test]
fn audit_keeps_both_address_forms_and_reports_new_pages() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let result = audit(
        &root,
        &json!({"size":20,"leading":24,"width":60,"height":27,"font":"MiSans","items":[
        {"key":"k","text":"凛音"},{"key":"k","text":"白夜同学","before":"白夜"},
        {"key":"other","text":"甲乙——"},{"key":"missing","text":"\u{10ffff}"}]}),
    )?;
    assert_eq!(result["checked"], 4);
    let warnings = result["issues"].to_string();
    for phrase in [
        "edit increases page count",
        "dynamic address changes page count",
        "line break inside ellipsis or dash",
        "missing glyph",
    ] {
        assert!(warnings.contains(phrase), "{warnings}");
    }
    assert_eq!(split_label("？？？／叶：你好"), ("？？？／叶", "你好"));
    Ok(())
}
