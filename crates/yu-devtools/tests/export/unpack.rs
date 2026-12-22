use yu_devtools::export::unpack::safe_component;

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
