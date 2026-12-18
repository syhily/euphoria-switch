mod codec;
pub use codec::Codec;

pub mod auto;

mod table_big5;
mod table_cp1252;
mod table_cp932;
mod table_cp949;
mod table_gbk;

use std::collections::HashMap;
use std::sync::OnceLock;

use yu_log::{Boundary, Diag};

use crate::code;

pub struct TableRef<const W: usize> {
    pub single_high: &'static [u16; 0x80],
    pub rows: &'static [[u16; W]],
    pub lead_lo: u8,
    lead_hi: u8,
    pub trail_lo: u8,
    trail_hi: u8,
}

pub const CP932_TABLE: TableRef<189> = TableRef {
    single_high: &table_cp932::SINGLE_HIGH,
    rows: &table_cp932::ROWS,
    lead_lo: table_cp932::LEAD_LO,
    lead_hi: table_cp932::LEAD_HI,
    trail_lo: table_cp932::TRAIL_LO,
    trail_hi: table_cp932::TRAIL_HI,
};

pub const GBK_TABLE: TableRef<191> = TableRef {
    single_high: &table_gbk::SINGLE_HIGH,
    rows: &table_gbk::ROWS,
    lead_lo: table_gbk::LEAD_LO,
    lead_hi: table_gbk::LEAD_HI,
    trail_lo: table_gbk::TRAIL_LO,
    trail_hi: table_gbk::TRAIL_HI,
};

pub const BIG5_TABLE: TableRef<191> = TableRef {
    single_high: &table_big5::SINGLE_HIGH,
    rows: &table_big5::ROWS,
    lead_lo: table_big5::LEAD_LO,
    lead_hi: table_big5::LEAD_HI,
    trail_lo: table_big5::TRAIL_LO,
    trail_hi: table_big5::TRAIL_HI,
};

pub const CP949_TABLE: TableRef<190> = TableRef {
    single_high: &table_cp949::SINGLE_HIGH,
    rows: &table_cp949::ROWS,
    lead_lo: table_cp949::LEAD_LO,
    lead_hi: table_cp949::LEAD_HI,
    trail_lo: table_cp949::TRAIL_LO,
    trail_hi: table_cp949::TRAIL_HI,
};

pub struct SingleByteTable {
    pub single_high: &'static [u16; 0x80],
}

impl SingleByteTable {
    fn step(&self, bytes: &[u8], at: usize) -> Option<(u16, usize)> {
        let byte = bytes[at];
        if byte < 0x80 {
            return Some((u16::from(byte), 1));
        }
        let unit = self.single_high[usize::from(byte) - 0x80];
        (unit != 0).then_some((unit, 1))
    }

    fn build_map(&self) -> HashMap<char, u16> {
        let mut map = HashMap::with_capacity(0x100);
        for (i, &unit) in self.single_high.iter().enumerate() {
            if unit != 0 {
                if let Some(ch) = char::from_u32(u32::from(unit)) {
                    map.insert(ch, 0x80 + i as u16);
                }
            }
        }
        map
    }
}

pub const CP1252_TABLE: SingleByteTable = SingleByteTable {
    single_high: &table_cp1252::SINGLE_HIGH,
};

impl<const W: usize> TableRef<W> {
    fn step(&self, bytes: &[u8], at: usize) -> Option<(u16, usize)> {
        let lead = bytes[at];
        let single = self.single_high[usize::from(lead) - 0x80];
        if single != 0 {
            return Some((single, 1));
        }
        if at + 1 < bytes.len() && (self.lead_lo..=self.lead_hi).contains(&lead) {
            let trail = bytes[at + 1];
            if (self.trail_lo..=self.trail_hi).contains(&trail) {
                let unit =
                    self.rows[usize::from(lead - self.lead_lo)][usize::from(trail - self.trail_lo)];
                if unit != 0 {
                    return Some((unit, 2));
                }
            }
        }
        None
    }

    fn build_map(&self, overrides: &[(u16, u16)]) -> HashMap<char, u16> {
        let mut map = HashMap::with_capacity(24_000);
        for (i, &unit) in self.single_high.iter().enumerate() {
            if unit != 0 {
                if let Some(ch) = char::from_u32(u32::from(unit)) {
                    map.insert(ch, 0x80 + i as u16);
                }
            }
        }
        for (r, row) in self.rows.iter().enumerate() {
            let lead = u16::from(self.lead_lo + r as u8);
            for (c, &unit) in row.iter().enumerate() {
                if unit != 0 {
                    if let Some(ch) = char::from_u32(u32::from(unit)) {
                        let trail = u16::from(self.trail_lo + c as u8);
                        map.entry(ch).or_insert(lead | (trail << 8));
                    }
                }
            }
        }
        for &(unit, code_point) in overrides {
            if let Some(ch) = char::from_u32(u32::from(unit)) {
                map.insert(ch, code_point);
            }
        }
        map
    }
}

const fn utf8_width(byte: u8) -> Option<usize> {
    match byte {
        0xc2..=0xdf => Some(2),
        0xe0..=0xef => Some(3),
        0xf0..=0xf4 => Some(4),
        _ => None,
    }
}

fn invalid(origin: &[u8], at: usize, detail: &str) -> Diag {
    Diag::fatal(code::CODEC_INVALID, Boundary::Format)
        .at_data(origin, at as u64)
        .with_detail(detail.to_string())
}

fn encode_map(codec: Codec) -> &'static HashMap<char, u16> {
    static CP932: OnceLock<HashMap<char, u16>> = OnceLock::new();
    static GBK: OnceLock<HashMap<char, u16>> = OnceLock::new();
    static BIG5: OnceLock<HashMap<char, u16>> = OnceLock::new();
    static CP949: OnceLock<HashMap<char, u16>> = OnceLock::new();
    static CP1252: OnceLock<HashMap<char, u16>> = OnceLock::new();
    static EMPTY: OnceLock<HashMap<char, u16>> = OnceLock::new();
    match codec {
        Codec::Cp932 => CP932.get_or_init(|| CP932_TABLE.build_map(&table_cp932::ALIAS_OVERRIDES)),
        Codec::Gbk => GBK.get_or_init(|| GBK_TABLE.build_map(&table_gbk::ALIAS_OVERRIDES)),
        Codec::Big5 => BIG5.get_or_init(|| BIG5_TABLE.build_map(&table_big5::ALIAS_OVERRIDES)),
        Codec::Cp949 => CP949.get_or_init(|| CP949_TABLE.build_map(&table_cp949::ALIAS_OVERRIDES)),
        Codec::Cp1252 => CP1252.get_or_init(|| CP1252_TABLE.build_map()),

        Codec::Utf8 => EMPTY.get_or_init(HashMap::new),
    }
}
