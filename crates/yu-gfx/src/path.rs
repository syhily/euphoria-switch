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
