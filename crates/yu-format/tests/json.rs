#![allow(clippy::unwrap_used)]

use yu_format::json::parse;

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
fn whitespace_and_key_order_produce_equal_values() {
    let compact = parse(r#"{"b":[1,2.5,null],"a":{"x":true,"y":"q\"z\n"},"c":[]}"#).unwrap();
    let spaced =
        parse("  {\n  \"c\": [], \"a\": {\"y\": \"q\\\"z\\n\", \"x\": true}, \"b\": [1, 2.5, null] }  ").unwrap();
    assert_eq!(compact, spaced);
    assert_eq!(compact.get("a").unwrap().get("y").unwrap().as_str(), Some("q\"z\n"));
}
