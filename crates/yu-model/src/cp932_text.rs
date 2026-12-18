#[inline]
pub fn is_lead(byte: u8) -> bool {
    (0x81..=0x9f).contains(&byte) || (0xe0..=0xfc).contains(&byte)
}

#[inline]
pub fn char_len_at(bytes: &[u8], i: usize) -> usize {
    if i < bytes.len() && is_lead(bytes[i]) && i + 1 < bytes.len() {
        2
    } else {
        1
    }
}

pub fn spans(bytes: &[u8]) -> Vec<(usize, usize)> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let step = char_len_at(bytes, i);
        out.push((i, i + step));
        i += step;
    }
    out
}

pub fn char_count(bytes: &[u8]) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < bytes.len() {
        i += char_len_at(bytes, i);
        n += 1;
    }
    n
}

pub fn slice_chars(bytes: &[u8], start: usize, end: usize) -> Vec<u8> {
    if start >= end {
        return Vec::new();
    }
    let spans = spans(bytes);
    let start = start.min(spans.len());
    let end = end.min(spans.len());
    if start >= end {
        return Vec::new();
    }
    let begin = spans[start].0;
    let stop = spans[end - 1].1;
    bytes[begin..stop].to_vec()
}
