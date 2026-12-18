use anyhow::Result;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;
use yu_translate::review::layout::*;
#[test]
fn derives_address_forms_from_script_assignments() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if !root.join("game/pac/bn.ypf").is_file() {
        return Ok(());
    }
    let rows =
        std::fs::read_to_string(root.join("switch/assets/translate/literals/literals.jsonl"))?;
    let translations: BTreeMap<String, String> = rows
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter_map(|row| {
            Some((
                row["key"].as_str()?.to_owned(),
                row["translation"].as_str()?.to_owned(),
            ))
        })
        .collect();
    let forms = addresses(&root, &translations)?;
    assert_eq!(forms, vec!["凛音".to_owned(), "白夜同学".to_owned()]);
    assert_eq!(
        split_address("白夜同学／凛音", "／"),
        vec!["白夜同学", "凛音"]
    );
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
