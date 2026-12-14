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
    if absolute {
        rest = &rest[1..];
        while rest.first() == Some(&b'/') {
            rest = &rest[1..];
        }
    }

    let mut segs: smallvec::SmallVec<[&[u8]; 16]> = smallvec::SmallVec::new();
    if !absolute {
        segs.push(DEFAULT_BASE);
    }
    for seg in rest.split(|&b| b == b'/') {
        if seg.is_empty() || seg == b"." {
            continue;
        }
        if seg == b".." {
            segs.pop();
            continue;
        }
        segs.push(seg);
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
            ":/b/c"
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
}
