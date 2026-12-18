mod wide;
use wide::WIDE_TO_NARROW;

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
