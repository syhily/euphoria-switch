#![allow(clippy::unwrap_used)]

use yu_format::json::parse;
use yu_format::json::to_compact;
use yu_format::json::to_pretty;

#[test]
fn parses_objects_arrays_and_escapes() {
    let value =
        parse(r#"{"name":"a\u3042","n":3,"flag":true,"list":[1,2.5,null,"x\"y"],"nested":{"k":-1e3}}"#).unwrap();
    assert_eq!(value.get("name").unwrap().as_str().unwrap(), "aあ");
    assert_eq!(value.get("n").unwrap().as_u64(), Some(3));
    assert_eq!(value.get("flag").unwrap().as_bool(), Some(true));
    assert_eq!(value.get("list").unwrap().as_array().unwrap().len(), 4);
    assert_eq!(value.get("nested").unwrap().get("k").unwrap().as_f64(), Some(-1000.0));
}

#[test]
fn rejects_trailing_and_unterminated() {
    assert!(parse("{\"a\":1} junk").is_err());
    assert!(parse("{\"a\":1").is_err());
    assert!(parse("\"unterminated").is_err());
}

#[test]
fn pretty_roundtrip_is_stable() {
    let text = "{\"b\":[1,2],\"a\":{\"x\":true}}";
    let value = parse(text).unwrap();
    let pretty = to_pretty(&value);
    let again = parse(&pretty).unwrap();
    assert_eq!(value, again);
    assert!(pretty.contains("\"a\": {"));
}

#[test]
fn compact_is_single_line_and_roundtrips() {
    let text = r#"{"b":[1,2.5,null],"a":{"x":true,"y":"q\"z\n"},"c":[]}"#;
    let value = parse(text).unwrap();
    let compact = to_compact(&value);
    assert!(!compact.contains('\n'), "multiple lines would break JSONL: {compact}");
    assert_eq!(parse(&compact).unwrap(), value);

    assert_eq!(parse(&to_pretty(&value)).unwrap(), value);
    assert!(compact.contains(r#""y":"q\"z\n""#), "{compact}");
}
