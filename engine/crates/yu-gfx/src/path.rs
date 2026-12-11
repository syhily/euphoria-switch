use crate::layer::LayerId;

pub const DEFAULT_BASE: &[u8] = b"W0";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedPath {
   
    pub path: LayerId,
   
    pub is_dir: bool,
}

pub fn normalize(id: &[u8], idno: Option<i64>, trailing_slash: bool) -> ParsedPath {
   
   
   
   
   
   
   
   
   
    if idno.is_none()
        && !trailing_slash
        && !id.is_empty()
        && id != b"."
        && id != b".."
        && !id.contains(&b'/')
        && id[0] != b':'
    {
        let mut out = Vec::with_capacity(id.len() + 4);
        out.extend_from_slice(b":/W0/");
        out.extend_from_slice(id);
        return ParsedPath {
            path: LayerId(out.into()),
            is_dir: false,
        };
    }
    let mut bytes = id.to_vec();
    if let Some(n) = idno {
        bytes.push(b'.');
        bytes.extend_from_slice(n.to_string().as_bytes());
    }
    normalize_bytes(&bytes, trailing_slash)
}

pub fn normalize_bytes(bytes: &[u8], trailing_slash: bool) -> ParsedPath {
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

    let mut segs: Vec<&[u8]> = Vec::new();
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

    let mut out = Vec::with_capacity(bytes.len() + 2);
    out.extend_from_slice(b":/");
    for (i, seg) in segs.iter().enumerate() {
        if i > 0 {
            out.push(b'/');
        }
        out.extend_from_slice(seg);
    }
    ParsedPath {
        path: LayerId(out.into()),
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
        Some(LayerId::new(b":/".to_vec()))
    } else {
        Some(LayerId::new(b[..pos].to_vec()))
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
    let mut b = parent.as_bytes().to_vec();
    if !b.ends_with(b"/") {
        b.push(b'/');
    }
    b.extend_from_slice(name);
    LayerId(b.into())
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
}
