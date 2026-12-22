#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use yu_sound::error::ALL_CODES;

#[test]
fn codes_are_unique_and_namespaced() {
    let mut seen = BTreeSet::new();
    for code in ALL_CODES {
        assert!(code.starts_with("snd."), "code outside snd.*: {code}");
        assert!(seen.insert(*code), "duplicate code: {code}");
    }
    assert_eq!(seen.len(), ALL_CODES.len());
}
