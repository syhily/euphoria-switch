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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_full_and_half_width() {
        let d = decode(b"A\x82\xB1B");
        assert_eq!(d.chars, vec!['A', 'こ', 'B']);
        assert_eq!(d.invalid, 0);
        assert_eq!(decode_char(b"\x82\xB1"), Some('こ'));
        assert_eq!(decode_char(b"A"), Some('A'));
    }

    #[test]
    fn ascii_punctuation_follows_cp932_not_shift_jis_strict() {
       
        assert_eq!(decode_char(&[0x5C]), Some('\\'));
        assert_eq!(decode_char(&[0x7E]), Some('~'));
    }

    #[test]
    fn rejects_non_single_char_input() {
        assert_eq!(decode_char(b""), None);
        assert_eq!(decode_char(b"AB"), None);
    }

    #[test]
    fn epilogue_text_decodes() {
       
        let bytes = [
            0x83, 0x47, 0x83, 0x73, 0x83, 0x8D, 0x81, 0x5B, 0x83, 0x4F, 0x81, 0x42,
        ];
        let d = decode(&bytes);
        assert_eq!(d.chars, vec!['エ', 'ピ', 'ロ', 'ー', 'グ', '。']);
        assert_eq!(d.invalid, 0);
    }
}
