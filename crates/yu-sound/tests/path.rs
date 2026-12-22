#![allow(clippy::unwrap_used)]

use yu_sound::path::normalize;

fn key(id: &[u8]) -> Vec<u8> {
    normalize(id).expect("id accepted").key
}

#[test]
fn relative_ids_get_sound_root_prefix() {
    assert_eq!(key(b"BGM/A1"), b"S0/BGM/A1");
    assert_eq!(key(b"BGM"), b"S0/BGM");
    assert_eq!(key(b"BGM/"), b"S0/BGM");
    assert_eq!(key(b"/BGM"), b"S0/BGM");
    assert_eq!(key(b"BGM//A1"), b"S0/BGM/A1");
    assert_eq!(key(b"BGM/./A1"), b"S0/BGM/A1");
    assert_eq!(key(b"BGM/X/../A1"), b"S0/BGM/A1");
}

#[test]
fn absolute_ids_skip_prefix() {
    assert_eq!(key(b":/S0/"), b"S0");
    assert_eq!(key(b":/S0/BGM/"), b"S0/BGM");
    assert_eq!(key(b":S0"), b"S0");
}

#[test]
fn trailing_slash_is_reported() {
    assert!(normalize(b"BGM/").unwrap().trailing_slash);
    assert!(normalize(b":/S0/").unwrap().trailing_slash);
    assert!(!normalize(b"BGM/A1").unwrap().trailing_slash);
    assert!(!normalize(b"BGM").unwrap().trailing_slash);
}

#[test]
fn empty_id_maps_to_root_with_slash() {
    let n = normalize(b"").unwrap();
    assert_eq!(n.key, b"S0/");
    assert!(!n.trailing_slash);
}

#[test]
fn space_is_rejected_on_slow_path_only() {
    assert!(normalize(b"BGM/A 1").is_none());

    assert_eq!(key(b"BGM A"), b"S0/BGM A");
}

#[test]
fn double_dot_at_tail_is_kept() {
    assert_eq!(key(b"BGM/.."), b"S0/BGM/..");
    assert_eq!(key(b"BGM/../A1"), b"S0/A1");
}
