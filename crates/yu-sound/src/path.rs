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
