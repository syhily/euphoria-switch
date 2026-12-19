use yu_format::Codec;
use yu_gfx::ImageFormat;

pub fn has_extension(key: &[u8], codec: Codec) -> bool {
    let name = last_component(key, codec);
    match name.iter().rposition(|&b| b == b'.') {
        Some(0) | None => false,
        Some(_) => true,
    }
}

pub fn last_component(key: &[u8], codec: Codec) -> &[u8] {
    let mut start = 0;
    let mut i = 0;
    while i < key.len() {
        let step = if key[i] >= 0x80 && codec.is_lead(key[i]) && i + 1 < key.len() {
            2
        } else {
            1
        };
        if step == 1 && (key[i] == b'/' || key[i] == b'\\') {
            start = i + 1;
        }
        i += step;
    }
    &key[start..]
}

pub(super) fn split_dir_name(key: &[u8], codec: Codec) -> (&[u8], &[u8]) {
    let name = last_component(key, codec);
    let dir_len = key.len() - name.len();
    (&key[..dir_len], name)
}

pub(super) fn strip_image_ext(text: &str) -> &str {
    const EXTS: [&str; 10] = [
        ".png", ".bmp", ".jpg", ".jpeg", ".gif", ".psb", ".ydg", ".jxl", ".qoi", ".avif",
    ];
    let bytes = text.as_bytes();
    for ext in EXTS {
        if bytes.len() > ext.len() && bytes[bytes.len() - ext.len()..].eq_ignore_ascii_case(ext.as_bytes()) {
            return &text[..bytes.len() - ext.len()];
        }
    }
    text
}

pub(super) fn ends_with_ascii_ci(name: &[u8], suffix: &[u8]) -> bool {
    name.len() >= suffix.len() && name[name.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
}

pub fn known_extension_format(key: &[u8]) -> Option<ImageFormat> {
    if ends_with_ascii_ci(key, b".png") {
        Some(ImageFormat::Png)
    } else if ends_with_ascii_ci(key, b".bmp") {
        Some(ImageFormat::Bmp)
    } else if ends_with_ascii_ci(key, b".jpg") || ends_with_ascii_ci(key, b".jpeg") {
        Some(ImageFormat::Jpg)
    } else if ends_with_ascii_ci(key, b".gif") {
        Some(ImageFormat::Gif)
    } else if ends_with_ascii_ci(key, b".psb") {
        Some(ImageFormat::Psb)
    } else if ends_with_ascii_ci(key, b".ydg") {
        Some(ImageFormat::Ydg)
    } else if ends_with_ascii_ci(key, b".jxl") {
        Some(ImageFormat::Jxl)
    } else if ends_with_ascii_ci(key, b".qoi") {
        Some(ImageFormat::Qoi)
    } else if ends_with_ascii_ci(key, b".avif") {
        Some(ImageFormat::Avif)
    } else if ends_with_ascii_ci(key, b".webp") {
        Some(ImageFormat::Webp)
    } else {
        None
    }
}
