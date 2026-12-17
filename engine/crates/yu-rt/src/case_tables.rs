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

static ASCII_FULL: [u16; 95] = [
    0x8140, 0x8149, 0x8168, 0x8194, 0x8190, 0x8193, 0x8195, 0x8166, 0x8169, 0x816a, 0x8196, 0x817b,
    0x8143, 0x817c, 0x8144, 0x815e, 0x824f, 0x8250, 0x8251, 0x8252, 0x8253, 0x8254, 0x8255, 0x8256,
    0x8257, 0x8258, 0x8146, 0x8147, 0x8183, 0x8181, 0x8184, 0x8148, 0x8197, 0x8260, 0x8261, 0x8262,
    0x8263, 0x8264, 0x8265, 0x8266, 0x8267, 0x8268, 0x8269, 0x826a, 0x826b, 0x826c, 0x826d, 0x826e,
    0x826f, 0x8270, 0x8271, 0x8272, 0x8273, 0x8274, 0x8275, 0x8276, 0x8277, 0x8278, 0x8279, 0x816d,
    0x818f, 0x816e, 0x814f, 0x8151, 0x8165, 0x8281, 0x8282, 0x8283, 0x8284, 0x8285, 0x8286, 0x8287,
    0x8288, 0x8289, 0x828a, 0x828b, 0x828c, 0x828d, 0x828e, 0x828f, 0x8290, 0x8291, 0x8292, 0x8293,
    0x8294, 0x8295, 0x8296, 0x8297, 0x8298, 0x8299, 0x829a, 0x816f, 0x8162, 0x8170, 0x8150,
];

static KANA_HALF: [u16; 63] = [
    0x4281, 0x7581, 0x7681, 0x4181, 0x4581, 0x9283, 0x4083, 0x4283, 0x4483, 0x4683, 0x4883, 0x8383,
    0x8583, 0x8783, 0x6283, 0x5b81, 0x4183, 0x4383, 0x4583, 0x4783, 0x4983, 0x4a83, 0x4c83, 0x4e83,
    0x5083, 0x5283, 0x5483, 0x5683, 0x5883, 0x5a83, 0x5c83, 0x5e83, 0x6083, 0x6383, 0x6583, 0x6783,
    0x6983, 0x6a83, 0x6b83, 0x6c83, 0x6d83, 0x6e83, 0x7183, 0x7483, 0x7783, 0x7a83, 0x7d83, 0x7e83,
    0x8083, 0x8183, 0x8283, 0x8483, 0x8683, 0x8883, 0x8983, 0x8a83, 0x8b83, 0x8c83, 0x8d83, 0x8f83,
    0x9383, 0x4a81, 0x4b81,
];

static WIDE_TO_NARROW: [WideToNarrow; 126] = [
    WideToNarrow {
        src: 0xa7,
        dst: 0x8340,
        span: 1,
    },
    WideToNarrow {
        src: 0xb1,
        dst: 0x8341,
        span: 1,
    },
    WideToNarrow {
        src: 0xa8,
        dst: 0x8342,
        span: 1,
    },
    WideToNarrow {
        src: 0xb2,
        dst: 0x8343,
        span: 1,
    },
    WideToNarrow {
        src: 0xa9,
        dst: 0x8344,
        span: 1,
    },
    WideToNarrow {
        src: 0xb3,
        dst: 0x8345,
        span: 1,
    },
    WideToNarrow {
        src: 0xaa,
        dst: 0x8346,
        span: 1,
    },
    WideToNarrow {
        src: 0xb4,
        dst: 0x8347,
        span: 1,
    },
    WideToNarrow {
        src: 0xab,
        dst: 0x8348,
        span: 1,
    },
    WideToNarrow {
        src: 0xb5,
        dst: 0x8349,
        span: 1,
    },
    WideToNarrow {
        src: 0xb6,
        dst: 0x834a,
        span: 2,
    },
    WideToNarrow {
        src: 0xb7,
        dst: 0x834c,
        span: 2,
    },
    WideToNarrow {
        src: 0xb8,
        dst: 0x834e,
        span: 2,
    },
    WideToNarrow {
        src: 0xb9,
        dst: 0x8350,
        span: 2,
    },
    WideToNarrow {
        src: 0xba,
        dst: 0x8352,
        span: 2,
    },
    WideToNarrow {
        src: 0xbb,
        dst: 0x8354,
        span: 2,
    },
    WideToNarrow {
        src: 0xbc,
        dst: 0x8356,
        span: 2,
    },
    WideToNarrow {
        src: 0xbd,
        dst: 0x8358,
        span: 2,
    },
    WideToNarrow {
        src: 0xbe,
        dst: 0x835a,
        span: 2,
    },
    WideToNarrow {
        src: 0xbf,
        dst: 0x835c,
        span: 2,
    },
    WideToNarrow {
        src: 0xc0,
        dst: 0x835e,
        span: 2,
    },
    WideToNarrow {
        src: 0xc1,
        dst: 0x8360,
        span: 2,
    },
    WideToNarrow {
        src: 0xaf,
        dst: 0x8362,
        span: 1,
    },
    WideToNarrow {
        src: 0xc2,
        dst: 0x8363,
        span: 2,
    },
    WideToNarrow {
        src: 0xc3,
        dst: 0x8365,
        span: 2,
    },
    WideToNarrow {
        src: 0xc4,
        dst: 0x8367,
        span: 2,
    },
    WideToNarrow {
        src: 0xc5,
        dst: 0x8369,
        span: 1,
    },
    WideToNarrow {
        src: 0xc6,
        dst: 0x836a,
        span: 1,
    },
    WideToNarrow {
        src: 0xc7,
        dst: 0x836b,
        span: 1,
    },
    WideToNarrow {
        src: 0xc8,
        dst: 0x836c,
        span: 1,
    },
    WideToNarrow {
        src: 0xc9,
        dst: 0x836d,
        span: 1,
    },
    WideToNarrow {
        src: 0xca,
        dst: 0x836e,
        span: 3,
    },
    WideToNarrow {
        src: 0xcb,
        dst: 0x8371,
        span: 3,
    },
    WideToNarrow {
        src: 0xcc,
        dst: 0x8374,
        span: 3,
    },
    WideToNarrow {
        src: 0xcd,
        dst: 0x8377,
        span: 3,
    },
    WideToNarrow {
        src: 0xce,
        dst: 0x837a,
        span: 3,
    },
    WideToNarrow {
        src: 0xcf,
        dst: 0x837d,
        span: 1,
    },
    WideToNarrow {
        src: 0xd0,
        dst: 0x837e,
        span: 1,
    },
    WideToNarrow {
        src: 0xd1,
        dst: 0x8380,
        span: 1,
    },
    WideToNarrow {
        src: 0xd2,
        dst: 0x8381,
        span: 1,
    },
    WideToNarrow {
        src: 0xd3,
        dst: 0x8382,
        span: 1,
    },
    WideToNarrow {
        src: 0xac,
        dst: 0x8383,
        span: 1,
    },
    WideToNarrow {
        src: 0xd4,
        dst: 0x8384,
        span: 1,
    },
    WideToNarrow {
        src: 0xad,
        dst: 0x8385,
        span: 1,
    },
    WideToNarrow {
        src: 0xd5,
        dst: 0x8386,
        span: 1,
    },
    WideToNarrow {
        src: 0xae,
        dst: 0x8387,
        span: 1,
    },
    WideToNarrow {
        src: 0xd6,
        dst: 0x8388,
        span: 1,
    },
    WideToNarrow {
        src: 0xd7,
        dst: 0x8389,
        span: 1,
    },
    WideToNarrow {
        src: 0xd8,
        dst: 0x838a,
        span: 1,
    },
    WideToNarrow {
        src: 0xd9,
        dst: 0x838b,
        span: 1,
    },
    WideToNarrow {
        src: 0xda,
        dst: 0x838c,
        span: 1,
    },
    WideToNarrow {
        src: 0xdb,
        dst: 0x838d,
        span: 1,
    },
    WideToNarrow {
        src: 0xdc,
        dst: 0x838e,
        span: 2,
    },
    WideToNarrow {
        src: 0xb2,
        dst: 0x8390,
        span: 1,
    },
    WideToNarrow {
        src: 0xb4,
        dst: 0x8391,
        span: 1,
    },
    WideToNarrow {
        src: 0xa6,
        dst: 0x8392,
        span: 1,
    },
    WideToNarrow {
        src: 0xdd,
        dst: 0x8393,
        span: 1,
    },
    WideToNarrow {
        src: 0xb3,
        dst: 0x8394,
        span: 1,
    },
    WideToNarrow {
        src: 0xb6,
        dst: 0x8395,
        span: 1,
    },
    WideToNarrow {
        src: 0xb9,
        dst: 0x8396,
        span: 1,
    },
    WideToNarrow {
        src: 0xa7,
        dst: 0x829f,
        span: 1,
    },
    WideToNarrow {
        src: 0xb1,
        dst: 0x82a0,
        span: 1,
    },
    WideToNarrow {
        src: 0xa8,
        dst: 0x82a1,
        span: 1,
    },
    WideToNarrow {
        src: 0xb2,
        dst: 0x82a2,
        span: 1,
    },
    WideToNarrow {
        src: 0xa9,
        dst: 0x82a3,
        span: 1,
    },
    WideToNarrow {
        src: 0xb3,
        dst: 0x82a4,
        span: 1,
    },
    WideToNarrow {
        src: 0xaa,
        dst: 0x82a5,
        span: 1,
    },
    WideToNarrow {
        src: 0xb4,
        dst: 0x82a6,
        span: 1,
    },
    WideToNarrow {
        src: 0xab,
        dst: 0x82a7,
        span: 1,
    },
    WideToNarrow {
        src: 0xb5,
        dst: 0x82a8,
        span: 1,
    },
    WideToNarrow {
        src: 0xb6,
        dst: 0x82a9,
        span: 2,
    },
    WideToNarrow {
        src: 0xb7,
        dst: 0x82ab,
        span: 2,
    },
    WideToNarrow {
        src: 0xb8,
        dst: 0x82ad,
        span: 2,
    },
    WideToNarrow {
        src: 0xb9,
        dst: 0x82af,
        span: 2,
    },
    WideToNarrow {
        src: 0xba,
        dst: 0x82b1,
        span: 2,
    },
    WideToNarrow {
        src: 0xbb,
        dst: 0x82b3,
        span: 2,
    },
    WideToNarrow {
        src: 0xbc,
        dst: 0x82b5,
        span: 2,
    },
    WideToNarrow {
        src: 0xbd,
        dst: 0x82b7,
        span: 2,
    },
    WideToNarrow {
        src: 0xbe,
        dst: 0x82b9,
        span: 2,
    },
    WideToNarrow {
        src: 0xbf,
        dst: 0x82bb,
        span: 2,
    },
    WideToNarrow {
        src: 0xc0,
        dst: 0x82bd,
        span: 2,
    },
    WideToNarrow {
        src: 0xc1,
        dst: 0x82bf,
        span: 2,
    },
    WideToNarrow {
        src: 0xaf,
        dst: 0x82c1,
        span: 1,
    },
    WideToNarrow {
        src: 0xc2,
        dst: 0x82c2,
        span: 2,
    },
    WideToNarrow {
        src: 0xc3,
        dst: 0x82c4,
        span: 2,
    },
    WideToNarrow {
        src: 0xc4,
        dst: 0x82c6,
        span: 2,
    },
    WideToNarrow {
        src: 0xc5,
        dst: 0x82c8,
        span: 1,
    },
    WideToNarrow {
        src: 0xc6,
        dst: 0x82c9,
        span: 1,
    },
    WideToNarrow {
        src: 0xc7,
        dst: 0x82ca,
        span: 1,
    },
    WideToNarrow {
        src: 0xc8,
        dst: 0x82cb,
        span: 1,
    },
    WideToNarrow {
        src: 0xc9,
        dst: 0x82cc,
        span: 1,
    },
    WideToNarrow {
        src: 0xca,
        dst: 0x82cd,
        span: 3,
    },
    WideToNarrow {
        src: 0xcb,
        dst: 0x82d0,
        span: 3,
    },
    WideToNarrow {
        src: 0xcc,
        dst: 0x82d3,
        span: 3,
    },
    WideToNarrow {
        src: 0xcd,
        dst: 0x82d6,
        span: 3,
    },
    WideToNarrow {
        src: 0xce,
        dst: 0x82d9,
        span: 3,
    },
    WideToNarrow {
        src: 0xcf,
        dst: 0x82dc,
        span: 1,
    },
    WideToNarrow {
        src: 0xd0,
        dst: 0x82dd,
        span: 1,
    },
    WideToNarrow {
        src: 0xd1,
        dst: 0x82de,
        span: 1,
    },
    WideToNarrow {
        src: 0xd2,
        dst: 0x82df,
        span: 1,
    },
    WideToNarrow {
        src: 0xd3,
        dst: 0x82e0,
        span: 1,
    },
    WideToNarrow {
        src: 0xac,
        dst: 0x82e1,
        span: 1,
    },
    WideToNarrow {
        src: 0xd4,
        dst: 0x82e2,
        span: 1,
    },
    WideToNarrow {
        src: 0xad,
        dst: 0x82e3,
        span: 1,
    },
    WideToNarrow {
        src: 0xd5,
        dst: 0x82e4,
        span: 1,
    },
    WideToNarrow {
        src: 0xae,
        dst: 0x82e5,
        span: 1,
    },
    WideToNarrow {
        src: 0xd6,
        dst: 0x82e6,
        span: 1,
    },
    WideToNarrow {
        src: 0xd7,
        dst: 0x82e7,
        span: 1,
    },
    WideToNarrow {
        src: 0xd8,
        dst: 0x82e8,
        span: 1,
    },
    WideToNarrow {
        src: 0xd9,
        dst: 0x82e9,
        span: 1,
    },
    WideToNarrow {
        src: 0xda,
        dst: 0x82ea,
        span: 1,
    },
    WideToNarrow {
        src: 0xdb,
        dst: 0x82eb,
        span: 1,
    },
    WideToNarrow {
        src: 0xdc,
        dst: 0x82ec,
        span: 2,
    },
    WideToNarrow {
        src: 0xb2,
        dst: 0x82ee,
        span: 1,
    },
    WideToNarrow {
        src: 0xb4,
        dst: 0x82ef,
        span: 1,
    },
    WideToNarrow {
        src: 0xa6,
        dst: 0x82f0,
        span: 1,
    },
    WideToNarrow {
        src: 0xdd,
        dst: 0x82f1,
        span: 1,
    },
    WideToNarrow {
        src: 0x20,
        dst: 0x8140,
        span: 1,
    },
    WideToNarrow {
        src: 0xa1,
        dst: 0x8142,
        span: 1,
    },
    WideToNarrow {
        src: 0xa2,
        dst: 0x8175,
        span: 1,
    },
    WideToNarrow {
        src: 0xa3,
        dst: 0x8176,
        span: 1,
    },
    WideToNarrow {
        src: 0xa4,
        dst: 0x8141,
        span: 1,
    },
    WideToNarrow {
        src: 0xa5,
        dst: 0x8145,
        span: 1,
    },
    WideToNarrow {
        src: 0xb0,
        dst: 0x815b,
        span: 1,
    },
    WideToNarrow {
        src: 0xde,
        dst: 0x814a,
        span: 1,
    },
    WideToNarrow {
        src: 0xdf,
        dst: 0x814b,
        span: 1,
    },
];

static TABLES: OnceLock<CaseTables> = OnceLock::new();

impl CaseTables {
    pub fn get() -> &'static CaseTables {
        TABLES.get_or_init(|| Self {
            ascii_full: ASCII_FULL.to_vec(),
            kana_half: KANA_HALF.to_vec(),
            wide_to_narrow: WIDE_TO_NARROW.to_vec(),
        })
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
        assert_eq!(
            &t.ascii_full[26..33],
            &[0x8146, 0x8147, 0x8183, 0x8181, 0x8184, 0x8148, 0x8197],
            "ASCII punctuation matches the 0474 engine table"
        );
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
