pub mod font;

pub const ALL_CODES: &[&str] = &[
    font::MISSING,
    font::MISSING_STYLE,
    font::GLYPH_MISSING,
    font::BAD_FACE,
    font::IO,
    font::UNVERIFIED,
    font::UNIMPLEMENTED,
    font::STYLE_RANGE,
];

#[must_use]
pub fn is_registered(code: &str) -> bool {
    ALL_CODES.contains(&code)
}
