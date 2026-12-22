use yu_format::Codec as TextCodec;

pub(super) fn decode_title(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    let text = TextCodec::Cp932.decode(bytes, b"ysbin/yscfg.ybn").ok()?;
    let trimmed = text.trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string();
    if trimmed.is_empty() { None } else { Some(trimmed) }
}
