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
        return Some(NormalizedId { key, trailing_slash });
    }

    let mut tmp: Vec<u8> = Vec::new();
    let rest = if id.first() == Some(&b':') {
        if id.get(1) == Some(&b'/') { &id[2..] } else { &id[1..] }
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
    Some(NormalizedId { key, trailing_slash })
}

const KNOWN_EXTENSIONS: [&[u8]; 3] = [b".ogg", b".wav", b".opus"];

pub fn normalize_name(file: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(file.len());
    let mut i = 0;
    while i < file.len() {
        let step = yu_model::cp932_text::char_len_at(file, i);
        if step == 2 {
            out.extend_from_slice(&file[i..i + step]);
            i += step;
            continue;
        }
        let b = file[i];
        out.push(match b {
            b'\\' => b'/',
            b'A'..=b'Z' => b + 0x20,
            other => other,
        });
        i += 1;
    }
    out
}

fn ends_with_ascii_ci(name: &[u8], suffix: &[u8]) -> bool {
    name.len() >= suffix.len() && name[name.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
}

pub(crate) fn load_candidates(file: &[u8], opus: bool) -> Vec<Vec<u8>> {
    let file = normalize_name(file);
    let mut out = vec![file.clone()];
    if KNOWN_EXTENSIONS.iter().any(|ext| ends_with_ascii_ci(&file, ext)) {
        return out;
    }
    let extra: &[&[u8]] = if opus {
        &[b".wav", b".ogg", b".opus"]
    } else {
        &[b".ogg", b".wav"]
    };
    out.extend(extra.iter().map(|ext| {
        let mut name = file.clone();
        name.extend_from_slice(ext);
        name
    }));
    out
}
