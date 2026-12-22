#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use yu_engine::uif::ApiMask;
use yu_engine::uif::parse_api_mask;
use yu_engine::uif::parse_bson;
use yu_engine::uif::parse_custom_api_sets;
use yu_engine::uif::strip_json_comments;
use yu_format::json;
use yu_format::json::Value;

#[test]
fn msg_api_set_only_covers_window_text() {
    let custom = BTreeMap::new();
    let mut evidence = Vec::new();
    let mask = parse_api_mask(Some(&json::Value::String("@MSG".into())), &custom, &mut evidence);
    assert!(mask.matches("nccreate"));
    assert!(mask.matches("settext"));
    assert!(!mask.matches("messageboxa"));
    assert!(!mask.matches("appendmenua"));
}

#[test]
fn custom_api_sets_override_defaults() {
    let tp = json::parse(
        r#"{
                "api_sets": {
                    "MSG": ["TextOutA"],
                    "GlyphRendering": ["@GetGlyphOutline", "@GetTextExtentExPoint"]
                }
            }"#,
    )
    .unwrap();
    let mut evidence = Vec::new();
    let custom = parse_custom_api_sets(&tp, &mut evidence);
    let mut evidence = Vec::new();
    let mask = parse_api_mask(Some(&json::Value::String("@MSG".into())), &custom, &mut evidence);
    assert!(mask.matches("textouta"));
    assert!(!mask.matches("nccreate"));
    let glyph = parse_api_mask(
        Some(&json::Value::String("@GlyphRendering".into())),
        &custom,
        &mut evidence,
    );
    assert!(glyph.matches("getglyphoutlinea"));
    assert!(glyph.matches("gettextextentexpointw"));
}

#[test]
fn star_mask_enables_all_apis() {
    let mut evidence = Vec::new();
    let mask = parse_api_mask(Some(&json::Value::String("*".into())), &BTreeMap::new(), &mut evidence);
    assert!(matches!(mask, ApiMask::All));
}

#[test]
fn json_comments_and_bom_are_stripped() {
    let text = "\u{feff}{ // line\n \"a\": 1, /* block */ \"b\": \"//x\" }";
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let value = json::parse(&strip_json_comments(text)).unwrap();
    assert_eq!(value.get("a").and_then(Value::as_u64), Some(1));
    assert_eq!(value.get("b").and_then(Value::as_str), Some("//x"));
}

#[test]
fn bson_roundtrip_supports_uif_config_subset() {
    fn doc(body: &[u8]) -> Vec<u8> {
        let mut out = ((body.len() + 5) as i32).to_le_bytes().to_vec();
        out.extend_from_slice(body);
        out.push(0);
        out
    }
    fn element(kind: u8, key: &str, payload: &[u8]) -> Vec<u8> {
        let mut out = vec![kind];
        out.extend_from_slice(key.as_bytes());
        out.push(0);
        out.extend_from_slice(payload);
        out
    }
    fn string_payload(value: &str) -> Vec<u8> {
        let mut out = ((value.len() + 1) as i32).to_le_bytes().to_vec();
        out.extend_from_slice(value.as_bytes());
        out.push(0);
        out
    }

    let enable = element(0x08, "enable", &[1]);
    let text_processor = element(0x03, "text_processor", &doc(&enable));
    let count = element(0x10, "count", &3i32.to_le_bytes());
    let mut bytes = doc(&[text_processor, count].concat());
    for byte in &mut bytes {
        *byte ^= 0xff;
    }
    let value = parse_bson(&bytes).unwrap();
    assert_eq!(
        value
            .get("text_processor")
            .and_then(|v| v.get("enable"))
            .and_then(Value::as_bool),
        Some(true)
    );
    assert_eq!(value.get("count").and_then(Value::as_u64), Some(3));

    let array_body: Vec<u8> = [
        element(0x02, "0", &string_payload("x")),
        element(0x02, "1", &string_payload("y")),
    ]
    .concat();
    let mut bytes = doc(&element(0x04, "rules", &doc(&array_body)));
    for byte in &mut bytes {
        *byte ^= 0xff;
    }
    let value = parse_bson(&bytes).unwrap();
    assert_eq!(
        value.get("rules").and_then(Value::as_array).map(|items| items.len()),
        Some(2)
    );
}
