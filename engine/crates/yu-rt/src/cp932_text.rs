#[inline]
pub fn is_lead(byte: u8) -> bool {
    (0x81..=0x9F).contains(&byte) || (0xE0..=0xFC).contains(&byte)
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

#[cfg(test)]
mod tests {
    use super::*;

   
   
   
   
    #[test]
    fn cp932_lead_bytes_are_two_byte_chars() {
        let s = vec![0x83, 0x54, 0x81, 0x5b, 0x83, 0x4e, 0x83, 0x8b];
        assert_eq!(char_count(&s), 4, "「サークル」 is 4 CP932 characters");
       
        assert_eq!(slice_chars(&s, 0, 4), s);
       
        assert_eq!(slice_chars(&s, 0, 1), vec![0x83, 0x54]);
        assert_eq!(slice_chars(&s, 1, 2), vec![0x81, 0x5b]);
    }

   
    #[test]
    fn mixed_ascii_and_double_byte() {
       
        let s = vec![b'a', 0x83, 0x54, b'b'];
        assert_eq!(char_count(&s), 3);
        assert_eq!(slice_chars(&s, 0, 2), vec![b'a', 0x83, 0x54]);
        assert_eq!(slice_chars(&s, 1, 3), vec![0x83, 0x54, b'b']);
    }

   
    #[test]
    fn truncated_trailing_lead_is_single() {
        let s = vec![b'A', 0x83];
        assert_eq!(char_count(&s), 2);
        assert_eq!(spans(&s), vec![(0, 1), (1, 2)]);
    }

    #[test]
    fn out_of_range_slices_are_empty() {
        let s = vec![0x83, 0x54];
        assert!(slice_chars(&s, 5, 9).is_empty());
        assert!(slice_chars(&s, 2, 1).is_empty());
    }
}
