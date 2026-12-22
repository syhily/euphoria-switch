#![allow(clippy::unwrap_used)]

use yu_gfx::layer::LayerId;
use yu_gfx::path::PATH_INTERN_LIMIT;
use yu_gfx::path::PathInterner;
use yu_gfx::path::depth;
use yu_gfx::path::is_root;
use yu_gfx::path::leaf;
use yu_gfx::path::normalize;
use yu_gfx::path::normalize_into;
use yu_gfx::path::parent;
use yu_gfx::path::space_error;
use yu_test_support::evidence;
use yu_test_support::repo_str;

fn n(id: &str) -> String {
    normalize(id.as_bytes(), None, false).path.display()
}

#[test]
fn idno_paths_match_manual_joins() {
    let n = |id: &str, no: Option<i64>| normalize(id.as_bytes(), no, false).path.display();
    assert_eq!(n("es.BT.NO", Some(7)), ":/W0/es.BT.NO.7");
    assert_eq!(n("es.BT.NO", Some(-7)), ":/W0/es.BT.NO.-7");
    assert_eq!(n("es.BT.NO", Some(0)), ":/W0/es.BT.NO.0");
    assert_eq!(n("es.BT.NO", None), ":/W0/es.BT.NO");
    assert_eq!(normalize(b":/a/../b//c/", None, false).path.display(), ":/b//c");
    assert!(normalize(b"layer", None, true).is_dir);
    assert_eq!(normalize(b"", None, false).path.display(), ":/W0");
}

#[test]
fn relative_ids_land_in_w0() {
    assert_eq!(n("ABC"), ":/W0/ABC");
    assert_eq!(n("./ABC"), ":/W0/ABC");
    assert_eq!(n("ABC/CG1"), ":/W0/ABC/CG1");
}

#[test]
fn empty_id_normalizes_to_w0_path() {
    assert_eq!(n(""), ":/W0");
}

#[test]
fn absolute_ids_ignore_current_base() {
    assert_eq!(n(":/TEMP"), ":/TEMP");
    assert_eq!(n(":/W3/ABC"), ":/W3/ABC");
}

#[test]
fn dotdot_clamps_at_root() {
    assert_eq!(n("../ABC"), ":/ABC");
    assert_eq!(n("../../ABC"), ":/ABC");
    assert_eq!(n("A/../B"), ":/W0/B");
}

#[test]
fn trailing_slash_marks_dir() {
    let p = normalize(b"ABC/", None, false);
    assert!(p.is_dir);
    assert_eq!(p.path.display(), ":/W0/ABC");
    let p = normalize(b":/W3/", None, false);
    assert!(p.is_dir);
    assert_eq!(p.path.display(), ":/W3");
}

#[test]
fn idno_is_dot_decimal_suffix() {
    let p = normalize(b"bg/title", Some(2), false);
    assert_eq!(p.path.display(), ":/W0/bg/title.2");
    assert!(!p.is_dir);

    let p = normalize(b"id", Some(-1), false);
    assert_eq!(p.path.display(), ":/W0/id.-1");
}

#[test]
fn parent_depth_leaf() {
    let p = normalize(b":/W0/ABC", None, false).path;
    assert_eq!(parent(&p).unwrap().display(), ":/W0");
    assert_eq!(depth(&p), 2);
    assert_eq!(leaf(&p), b"ABC");
    assert!(is_root(&LayerId::new(b":/")));
}

#[test]
fn interner_reuses_immutable_ids_without_retaining_input_buffers() {
    let mut interner = PathInterner::default();
    let mut raw = b"BT".to_vec();
    let first = interner.normalize(&raw, None, false);
    raw[0] = b'X';
    let changed = interner.normalize(&raw, None, false);
    assert_eq!(first.path.as_bytes(), b":/W0/BT");
    assert_eq!(changed.path.as_bytes(), b":/W0/XT");
    let hit = interner.normalize(b"BT", None, false);
    assert_eq!(first.path.as_bytes().as_ptr(), hit.path.as_bytes().as_ptr());
    assert_eq!(interner.stats(), (1, 2, 2));
    let numbered = interner.normalize(b"BT", Some(2), false);
    assert_eq!(numbered.path.as_bytes(), b":/W0/BT.2");
    let group = interner.normalize(b"BT/", None, true);
    assert!(group.is_dir);
    assert_eq!(interner.stats(), (1, 2, 2));
}

#[test]
fn interner_stays_bounded_under_unique_names() {
    let mut interner = PathInterner::default();
    for index in 0..=PATH_INTERN_LIMIT {
        let id = format!("L{index}");
        interner.normalize(id.as_bytes(), None, false);
    }
    assert!(interner.stats().2 <= PATH_INTERN_LIMIT);
    let first = interner.normalize(b"hot", None, false);
    let second = interner.normalize(b"hot", None, false);
    assert_eq!(first.path.as_bytes().as_ptr(), second.path.as_bytes().as_ptr());
}

#[test]
fn borrow_slice_lookup_matches_layer_id() {
    let mut map = rustc_hash::FxHashMap::default();
    let long = normalize(b"BT.MASKES.CONFIG.ALWAYSTOP=0=1", None, false).path;
    map.insert(long, 42u32);
    let mut buf = smallvec::SmallVec::<[u8; 64]>::new();
    assert!(!normalize_into(
        b"BT.MASKES.CONFIG.ALWAYSTOP=0=1",
        None,
        false,
        &mut buf
    ));
    assert_eq!(map.get(buf.as_slice()), Some(&42));
    assert_eq!(
        std::mem::size_of::<LayerId>(),
        std::mem::size_of::<std::sync::Arc<[u8]>>()
    );
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn normalize_matches_the_real_id_classifier() {
    let quirks: &[(&[u8], &[u8])] = &[(b"../", b"W"), (b":/", b"")];
    let mut rows = 0;
    let mut quirks_seen = 0;
    let mut mismatches = Vec::new();
    for text in [
        repo_str!("/reverse/evidence/path_normalize_vectors.tsv"),
        repo_str!("/reverse/evidence/path_normalize_vectors_game.tsv"),
    ] {
        for line in text.lines().skip(1) {
            let mut fields = line.split('\t');
            let id = unhex(fields.next().unwrap());
            let flag: u8 = fields.next().unwrap().parse().unwrap();
            let dir: i32 = fields.next().unwrap().parse().unwrap();
            let out = unhex(fields.next().unwrap());
            let _src_after = fields.next().unwrap();
            let error = fields.next().unwrap();
            assert_eq!(dir == -1, space_error(&id) && flag == 0, "{}", hex(&id));
            assert_eq!(error != "-", dir == -1, "{}", hex(&id));
            if dir == -1 {
                continue;
            }
            let mut buf = smallvec::SmallVec::<[u8; 64]>::new();
            let is_dir = normalize_into(&id, None, false, &mut buf);
            if let Some((_, real)) = quirks.iter().find(|(q, _)| *q == id.as_slice()) {
                quirks_seen += 1;
                assert_eq!(out.as_slice(), *real, "{}", hex(&id));
                assert_eq!(dir, 0, "{}", hex(&id));
                assert_eq!(buf.as_slice(), b":/", "{}", hex(&id));
                continue;
            }
            let mut expect = b":/".to_vec();
            expect.extend_from_slice(out.strip_suffix(b"/").unwrap_or(&out));
            if buf.as_slice() != expect.as_slice() || is_dir != (dir == 1) {
                mismatches.push(format!(
                    "{} ({:?}) -> {:?} dir {dir}, port {:?} dir {is_dir}",
                    hex(&id),
                    String::from_utf8_lossy(&id),
                    String::from_utf8_lossy(&out),
                    String::from_utf8_lossy(&buf)
                ));
            }
            rows += 1;
        }
    }
    assert_eq!(quirks_seen, 8);
    assert!(
        mismatches.is_empty(),
        "{} of {rows} rows differ:\n{}",
        mismatches.len(),
        mismatches.iter().take(60).cloned().collect::<Vec<_>>().join("\n")
    );
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn classifier_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;

    let diff = evidence!("path_normalize_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "sdk_rows"), "41140");
    assert_eq!(get(&diff, "game_rows"), "41140");
    assert_eq!(get(&diff, "identical"), "true");
    assert_eq!(get(&diff, "twins.function"), "\"0x40d00c\"");
    assert_eq!(get(&diff, "twins.special_table"), "\"0x667860\"");
}
