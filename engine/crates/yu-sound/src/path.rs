pub const SOUND_ROOT: &[u8] = b"S0";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NormalizedId {
   
    pub key: Vec<u8>,
   
    pub trailing_slash: bool,
}

pub fn normalize(id: &[u8]) -> Option<NormalizedId> {
    let trailing_slash = id.last() == Some(&b'/');
    let special = id.iter().any(|&b| b == b'.' || b == b'/' || b == b':');
    if !special {
       
       
        let mut key = SOUND_ROOT.to_vec();
        key.push(b'/');
        key.extend_from_slice(id);
        return Some(NormalizedId {
            key,
            trailing_slash,
        });
    }
   
    let mut tmp: Vec<u8> = Vec::new();
    let rest = if id.first() == Some(&b':') {
        if id.get(1) == Some(&b'/') {
            &id[2..]
        } else {
            &id[1..]
        }
    } else {
        tmp.extend_from_slice(SOUND_ROOT);
        if id.first() != Some(&b'/') {
            tmp.push(b'/');
        }
        tmp.extend_from_slice(id);
        &[][..]
    };
    if !rest.is_empty() {
        tmp.extend_from_slice(rest);
    }
    if tmp.contains(&b' ') {
        return None;
    }
   
   
    let mut segs: Vec<&[u8]> = Vec::new();
    let mut start = 0usize;
    for i in 0..=tmp.len() {
        if i == tmp.len() || tmp[i] == b'/' {
            segs.push(&tmp[start..i]);
            start = i + 1;
        }
    }
    let mut out: Vec<&[u8]> = Vec::new();
    let last = segs.len().saturating_sub(1);
    for (k, seg) in segs.iter().enumerate() {
        if seg.is_empty() {
            continue;
        }
        if *seg == b"." && k != last {
            continue;
        }
        if *seg == b".." && k != last {
            out.pop();
            continue;
        }
        out.push(seg);
    }
    let mut key = Vec::new();
    for (i, seg) in out.iter().enumerate() {
        if i != 0 {
            key.push(b'/');
        }
        key.extend_from_slice(seg);
    }
    Some(NormalizedId {
        key,
        trailing_slash,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
