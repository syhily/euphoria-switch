#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DecodedText {
    pub chars: Vec<char>,

    pub invalid: usize,
}

#[must_use]
pub fn decode(bytes: &[u8]) -> DecodedText {
    let (text, _, had_errors) = encoding_rs::SHIFT_JIS.decode(bytes);
    let chars: Vec<char> = text.chars().collect();
    let invalid = if had_errors {
        chars.iter().filter(|&&c| c == '\u{FFFD}').count().max(1)
    } else {
        0
    };
    DecodedText { chars, invalid }
}

#[must_use]
pub fn decode_char(bytes: &[u8]) -> Option<char> {
    let decoded = decode(bytes);
    if decoded.invalid > 0 || decoded.chars.len() != 1 {
        return None;
    }
    Some(decoded.chars[0])
}
