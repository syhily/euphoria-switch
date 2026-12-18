use std::collections::BTreeSet;
use yu_log::code::*;

#[test]
fn codes_are_unique() {
    let mut seen = BTreeSet::new();
    for code in ALL_CODES {
        assert!(seen.insert(*code), "duplicate code: {code}");
    }
}

#[test]
fn codes_have_namespace_prefix() {
    for code in ALL_CODES {
        assert!(
            code.starts_with("vfs.") || code.starts_with("log."),
            "code lacks registered namespace: {code}"
        );
    }
}
