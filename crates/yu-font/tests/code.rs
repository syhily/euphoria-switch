#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use yu_font::code::ALL_CODES;

#[test]
fn codes_are_unique_and_namespaced() {
    let mut seen = BTreeSet::new();
    for code in ALL_CODES {
        assert!(seen.insert(*code), "duplicate code: {code}");
        assert!(code.starts_with("font."), "bad namespace: {code}");
    }
}
