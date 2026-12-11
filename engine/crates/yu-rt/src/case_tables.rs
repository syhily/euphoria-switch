use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WideToNarrow {
    pub src: u8,
    pub dst: u16,
    pub span: u8,
}

#[derive(Debug)]
pub struct CaseTables {
    pub ascii_full: Vec<u16>,
    pub kana_half: Vec<u16>,
    pub wide_to_narrow: Vec<WideToNarrow>,
}

static TABLES: OnceLock<CaseTables> = OnceLock::new();

impl CaseTables {
   
    pub fn get() -> &'static CaseTables {
        TABLES.get_or_init(|| Self::parse(include_str!("../data/case-tables-0495.tsv")))
    }

    fn parse(text: &str) -> Self {
        let mut ascii_full = Vec::new();
        let mut kana_half = Vec::new();
        let mut wide_to_narrow = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut it = line.split('\t');
            match it.next() {
                Some("A") => {
                    if let Some(v) = it.next().and_then(|s| u16::from_str_radix(s, 16).ok()) {
                        ascii_full.push(v);
                    }
                }
                Some("K") => {
                    if let Some(v) = it.next().and_then(|s| u16::from_str_radix(s, 16).ok()) {
                        kana_half.push(v);
                    }
                }
                Some("S") => {
                    let (Some(src), Some(dst), Some(span)) = (
                        it.next().and_then(|s| u8::from_str_radix(s, 16).ok()),
                        it.next().and_then(|s| u16::from_str_radix(s, 16).ok()),
                        it.next().and_then(|s| s.parse::<u8>().ok()),
                    ) else {
                        continue;
                    };
                    wide_to_narrow.push(WideToNarrow { src, dst, span });
                }
                _ => {}
            }
        }
        Self {
            ascii_full,
            kana_half,
            wide_to_narrow,
        }
    }
}

fn char_len(codec: yu_format::Codec, b: u8) -> usize {
    if codec.is_lead(b) {
        2
    } else {
        1
    }
}

fn han_char(c: u8) -> u16 {
    let t = CaseTables::get();
    if (0x20..=0x7e).contains(&c) {
        return t.ascii_full[(c - 0x20) as usize];
    }
    if c == 0xdc {
        return 0x838f;
    }
    if (0xa1..=0xdf).contains(&c) {
        for e in &t.wide_to_narrow {
            if c == e.src {
                return e.dst;
            }
        }
    }
    u16::from(c)
}

fn zen_code(code: u16) -> u16 {
    let t = CaseTables::get();
    if let Some(i) = t.ascii_full.iter().position(|&v| v == code) {
        return 0x20 + i as u16;
    }
    if code > 0x8396 {
        return code;
    }
    for e in &t.wide_to_narrow {
        if code == e.dst {
            return u16::from(e.src);
        }
       
        if (code ^ e.dst) & 0xff00 == 0 && code > e.dst && code - e.dst < u16::from(e.span) {
            return u16::from(e.src);
        }
    }
    code
}

pub fn hantozen(bytes: &[u8]) -> Vec<u8> {
    hantozen_with(bytes, yu_format::Codec::Cp932)
}

pub fn hantozen_with(bytes: &[u8], codec: yu_format::Codec) -> Vec<u8> {
    let t = CaseTables::get();
    let mut out = Vec::with_capacity(bytes.len() * 2);
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        let len = char_len(codec, c);
        if len > 1 {
           
            let end = (i + len).min(bytes.len());
            out.extend_from_slice(&bytes[i..end]);
            i = end;
            continue;
        }
        if (0xa1..=0xdf).contains(&c) {
           
           
            let v = t.kana_half[(c - 0xa1) as usize];
            out.push((v & 0xff) as u8);
            out.push((v >> 8) as u8);
        } else {
            let e = han_char(c);
            if (e & 0xff) as u8 == c {
                out.push(c);
            } else {
                out.push((e >> 8) as u8);
                out.push((e & 0xff) as u8);
            }
        }
        i += 1;
    }
    out
}

pub fn zentohan(bytes: &[u8]) -> Vec<u8> {
    zentohan_with(bytes, yu_format::Codec::Cp932)
}

pub fn zentohan_with(bytes: &[u8], codec: yu_format::Codec) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if char_len(codec, c) == 2 && i + 1 < bytes.len() {
            let code = (u16::from(c) << 8) | u16::from(bytes[i + 1]);
            let mapped = zen_code(code);
            if mapped == code {
                out.push(c);
                out.push(bytes[i + 1]);
            } else {
                out.push((mapped & 0xff) as u8);
            }
            i += 2;
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_have_official_sizes() {
        let t = CaseTables::get();
        assert_eq!(t.ascii_full.len(), 95);
        assert_eq!(t.kana_half.len(), 63);
        assert_eq!(t.wide_to_narrow.len(), 126);
        assert_eq!(t.ascii_full[0], 0x8140, "ASCII 空格 → 全角空格");
    }

    #[test]
    fn hantozen_ascii_and_halfwidth_katakana() {
       
        assert_eq!(hantozen(b"A"), vec![0x82, 0x60]);
        assert_eq!(hantozen(b"1"), vec![0x82, 0x50]);
       
        assert_eq!(hantozen(&[0xb1]), vec![0x83, 0x41]);
       
        assert_eq!(hantozen(&[0x82, 0xa0]), vec![0x82, 0xa0]);
    }

    #[test]
    fn zentohan_reverses_both_tables() {
        assert_eq!(zentohan(&[0x82, 0x60]), b"A".to_vec());
        assert_eq!(zentohan(&[0x83, 0x41]), vec![0xb1]);
       
        assert_eq!(zentohan(&[0x88, 0x9f]), vec![0x88, 0x9f]);
       
        assert_eq!(zentohan(b"abc"), b"abc".to_vec());
    }
}
