use crate::layer::LayerId;

pub const DEFAULT_BASE: &[u8] = b"W0";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedPath {
    pub path: LayerId,

    pub is_dir: bool,
}

pub const PATH_INTERN_LIMIT: usize = 4096;

#[derive(Default)]
pub struct PathInterner {
    entries: rustc_hash::FxHashMap<Vec<u8>, ParsedPath>,
    hits: u64,
    misses: u64,
}

impl PathInterner {
    pub fn normalize(&mut self, id: &[u8], idno: Option<i64>, trailing_slash: bool) -> ParsedPath {
        if idno.is_some() || trailing_slash || id.ends_with(b"/") {
            return normalize(id, idno, trailing_slash);
        }
        if let Some(parsed) = self.entries.get(id) {
            self.hits = self.hits.saturating_add(1);
            return parsed.clone();
        }
        self.misses = self.misses.saturating_add(1);
        let parsed = normalize(id, idno, trailing_slash);
        if self.entries.len() >= PATH_INTERN_LIMIT {
            self.entries.clear();
        }
        self.entries.insert(id.to_vec(), parsed.clone());
        parsed
    }

    pub fn stats(&self) -> (u64, u64, usize) {
        (self.hits, self.misses, self.entries.len())
    }
}

pub fn normalize_into(
    id: &[u8],
    idno: Option<i64>,
    trailing_slash: bool,
    out: &mut smallvec::SmallVec<[u8; 64]>,
) -> bool {
    out.clear();
    if idno.is_none()
        && !trailing_slash
        && !id.is_empty()
        && id != b"."
        && id != b".."
        && !id.contains(&b'/')
        && id[0] != b':'
    {
        out.extend_from_slice(b":/W0/");
        out.extend_from_slice(id);
        return false;
    }
    let mut bytes = smallvec::SmallVec::<[u8; 64]>::new();
    bytes.extend_from_slice(id);
    if let Some(n) = idno {
        bytes.push(b'.');
        let mut digits = [0u8; 20];
        let mut len = 0;
        let mut value = n.unsigned_abs();
        loop {
            digits[len] = b'0' + (value % 10) as u8;
            len += 1;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        if n < 0 {
            bytes.push(b'-');
        }
        for &d in digits[..len].iter().rev() {
            bytes.push(d);
        }
    }
    normalize_bytes_into(&bytes, trailing_slash, out)
}

pub fn normalize_bytes_into(
    bytes: &[u8],
    trailing_slash: bool,
    out: &mut smallvec::SmallVec<[u8; 64]>,
) -> bool {
    out.clear();
    let mut is_dir = trailing_slash;
    let mut rest = bytes;

    while rest.last() == Some(&b'/') {
        is_dir = true;
        rest = &rest[..rest.len() - 1];
    }
    let absolute = rest.first() == Some(&b':');
    let base: &[u8] = if absolute { b"" } else { DEFAULT_BASE };
    if absolute {
        rest = &rest[1..];
    }
    if rest.first() == Some(&b'/') {
        rest = &rest[1..];
    }
    let mut segs: smallvec::SmallVec<[&[u8]; 16]> = smallvec::SmallVec::new();
    if !base.is_empty() {
        segs.push(base);
    }
    if !rest.is_empty() {
        let parts: smallvec::SmallVec<[&[u8]; 32]> = rest.split(|&b| b == b'/').collect();
        for (i, seg) in parts.iter().enumerate() {
            let followed = i + 1 < parts.len() || is_dir;
            if followed && *seg == b".." {
                while segs.last().is_some_and(|s| s.is_empty()) {
                    segs.pop();
                }
                segs.pop();
                while segs.last().is_some_and(|s| s.is_empty()) {
                    segs.pop();
                }
                continue;
            }
            if followed && *seg == b"." {
                continue;
            }
            segs.push(seg);
        }
    }

    out.extend_from_slice(b":/");
    for (i, seg) in segs.iter().enumerate() {
        if i > 0 {
            out.push(b'/');
        }
        out.extend_from_slice(seg);
    }
    is_dir
}

/// The classifier's error case: an ID with a path-special byte (`.`, `:`, `/`) holding a space.
/// The engine raises error 100242 and the handler returns -1; a lead byte takes its trail byte
/// with it, so `0x81 0x20` is not a space. An ID without a path-special byte skips the check.
pub fn space_error(id: &[u8]) -> bool {
    if !id.iter().any(|&b| b == b'.' || b == b':' || b == b'/') {
        return false;
    }
    let mut lead = false;
    for &b in id {
        if lead {
            lead = false;
            continue;
        }
        if b == b' ' {
            return true;
        }
        lead = matches!(b, 0x81..=0x9f | 0xe0..=0xef);
    }
    false
}

pub fn normalize(id: &[u8], idno: Option<i64>, trailing_slash: bool) -> ParsedPath {
    let mut out = smallvec::SmallVec::<[u8; 64]>::new();
    let is_dir = normalize_into(id, idno, trailing_slash, &mut out);
    ParsedPath {
        path: LayerId::from_slice(&out),
        is_dir,
    }
}

pub fn normalize_bytes(bytes: &[u8], trailing_slash: bool) -> ParsedPath {
    let mut out = smallvec::SmallVec::<[u8; 64]>::new();
    let is_dir = normalize_bytes_into(bytes, trailing_slash, &mut out);
    ParsedPath {
        path: LayerId::from_slice(&out),
        is_dir,
    }
}

pub fn parent(path: &LayerId) -> Option<LayerId> {
    let b = path.as_bytes();
    if b == b":/" {
        return None;
    }
    let pos = b.iter().rposition(|&x| x == b'/')?;
    if pos <= 1 {
        Some(LayerId::from_slice(b":/"))
    } else {
        Some(LayerId::from_slice(&b[..pos]))
    }
}

pub fn depth(path: &LayerId) -> usize {
    let b = path.as_bytes();
    if b == b":/" {
        return 0;
    }
    b.iter().filter(|&&x| x == b'/').count()
}

pub fn leaf(path: &LayerId) -> &[u8] {
    let b = path.as_bytes();
    match b.iter().rposition(|&x| x == b'/') {
        Some(i) => &b[i + 1..],
        None => b,
    }
}

pub fn child(parent: &LayerId, name: &[u8]) -> LayerId {
    let mut b = smallvec::SmallVec::<[u8; 64]>::new();
    b.extend_from_slice(parent.as_bytes());
    if !b.ends_with(b"/") {
        b.push(b'/');
    }
    b.extend_from_slice(name);
    LayerId::from_slice(&b)
}

pub fn is_root(path: &LayerId) -> bool {
    path.as_bytes() == b":/"
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(
            normalize(b":/a/../b//c/", None, false).path.display(),
            ":/b//c"
        );
        assert_eq!(normalize(b"layer", None, true).is_dir, true);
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
        assert!(is_root(&LayerId::new(b":/".to_vec())));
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
        assert_eq!(
            first.path.as_bytes().as_ptr(),
            second.path.as_bytes().as_ptr()
        );
    }

    #[test]
    fn borrow_slice_lookup_matches_layer_id() {
        let mut map = rustc_hash::FxHashMap::default();
        let long = normalize(b"BT.MASKES.CONFIG.ALWAYSTOP=0=1", None, false).path;
        map.insert(long.clone(), 42u32);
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

    /// `path_normalize_vectors{_game}.tsv`: the real ID classifier (`0x40ccbc`, game `0x40d00c`)
    /// over the phase-IV trace IDs and the edge list, both flag values
    /// (`reverse/scripts/run_path_normalize_vectors.py`). The engine path is the port's without
    /// the `:/` root prefix; a return of 1 marks an ID ending in `/`, -1 the space error. Two
    /// engine quirks are recorded rather than copied: popping the base with `../` leaves the
    /// base's first byte (`W`), and the empty absolute ID `:/` writes nothing; both name no
    /// layer, the port answers the root.
    #[test]
    fn normalize_matches_the_real_id_classifier() {
        let quirks: &[(&[u8], &[u8])] = &[(b"../", b"W"), (b":/", b"")];
        let mut rows = 0;
        let mut quirks_seen = 0;
        let mut mismatches = Vec::new();
        for text in [
            include_str!("../../../../reverse/evidence/path_normalize_vectors.tsv"),
            include_str!("../../../../reverse/evidence/path_normalize_vectors_game.tsv"),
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
            mismatches
                .iter()
                .take(60)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
        );
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// `path_normalize_vectors_game_diff.json`: the game build's classifier (`0x40d00c`, table
    /// `0x667860`) answers the same 41140 rows as the SDK's.
    #[test]
    fn classifier_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let diff = rows(include_str!(
            "../../../../reverse/evidence/path_normalize_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "sdk_rows"), "41140");
        assert_eq!(get(&diff, "game_rows"), "41140");
        assert_eq!(get(&diff, "identical"), "true");
        assert_eq!(get(&diff, "twins.function"), "\"0x40d00c\"");
        assert_eq!(get(&diff, "twins.special_table"), "\"0x667860\"");
    }
}
