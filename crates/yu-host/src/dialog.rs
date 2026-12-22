use yu_format::text::TextCodec;
use yu_format::text::TunnelTable;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogAnswer {
    pub button: u8,
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogTexts {
    pub caption: String,
    pub text: String,
    pub default_input: String,
}

pub fn decode_dialog_text(
    codec: yu_format::Codec,
    tunnel: Option<&TunnelTable>,
    bytes: &[u8],
    origin: &[u8],
) -> String {
    if let Some(t) = tunnel {
        let (chars, _) = TextCodec::with_tunnel(codec, t).decode_lossy(bytes);
        return chars.into_iter().collect();
    }
    codec
        .decode(bytes, origin)
        .unwrap_or_else(|_| String::from_utf8_lossy(bytes).into_owned())
}

pub fn decode_dialog_texts(
    codec: yu_format::Codec,
    tunnel: Option<&TunnelTable>,
    caption: &[u8],
    text: &[u8],
    default_input: &[u8],
) -> DialogTexts {
    DialogTexts {
        caption: decode_dialog_text(codec, tunnel, caption, b"dialog-caption"),
        text: decode_dialog_text(codec, tunnel, text, b"dialog-text"),
        default_input: decode_dialog_text(codec, tunnel, default_input, b"dialog-input"),
    }
}
