pub mod font {
   
    pub const MISSING: &str = "font.missing";
   
   
    pub const MISSING_STYLE: &str = "font.missing_style";
   
    pub const GLYPH_MISSING: &str = "font.glyph_missing";
   
    pub const BAD_FACE: &str = "font.bad_face";
   
    pub const IO: &str = "font.io";
   
    pub const SYSTEM_UNAVAILABLE: &str = "font.system_unavailable";
   
   
    pub const UNVERIFIED: &str = "font.unverified";
   
    pub const UNIMPLEMENTED: &str = "font.unimplemented";
   
    pub const STYLE_RANGE: &str = "font.style_range";
}

pub const ALL_CODES: &[&str] = &[
    font::MISSING,
    font::MISSING_STYLE,
    font::GLYPH_MISSING,
    font::BAD_FACE,
    font::IO,
    font::SYSTEM_UNAVAILABLE,
    font::UNVERIFIED,
    font::UNIMPLEMENTED,
    font::STYLE_RANGE,
];

#[must_use]
pub fn is_registered(code: &str) -> bool {
    ALL_CODES.contains(&code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn codes_are_unique_and_namespaced() {
        let mut seen = BTreeSet::new();
        for code in ALL_CODES {
            assert!(seen.insert(*code), "duplicate code: {code}");
            assert!(code.starts_with("font."), "bad namespace: {code}");
        }
    }
}
