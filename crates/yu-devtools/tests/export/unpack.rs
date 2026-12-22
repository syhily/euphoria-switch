use yu_devtools::export::unpack::parse_name_codec;
use yu_devtools::export::unpack::safe_component;
use yu_format::Codec as TextCodec;

#[test]
fn safe_component_strips_windows_unsafe_chars() {
    assert_eq!(safe_component("a:b*c?.txt").as_deref(), Some("a_b_c_.txt"));
    assert_eq!(safe_component("..").as_deref(), None);
    assert_eq!(safe_component(" CON ").as_deref(), Some("_ CON"));
}

#[test]
fn safe_component_keeps_japanese_names() {
    assert_eq!(safe_component("キャラ名定義.txt").as_deref(), Some("キャラ名定義.txt"));
}

#[test]
fn parse_name_codec_validates_values() {
    assert_eq!(parse_name_codec(None).unwrap(), TextCodec::Cp932);
    assert_eq!(parse_name_codec(Some("gbk")).unwrap(), TextCodec::Gbk);
    assert_eq!(parse_name_codec(Some("utf8")).unwrap(), TextCodec::Utf8);
    assert!(parse_name_codec(Some("unknown")).is_err());
}
