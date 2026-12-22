use yu_model::text::TextState;

#[test]
fn fold_text_out_cp932_keeps_double_byte_and_ascii_spaces_other() {
    assert_eq!(
        TextState::fold_text_out_bytes(yu_format::Codec, &[0x82, 0xa0, b'\n', b'A']),
        vec![0x82, 0xa0, b' ', b'A']
    );
}
