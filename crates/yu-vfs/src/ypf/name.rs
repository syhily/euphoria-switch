use crate::ypf::hash::build_table;

pub(super) const NAME_LEN_SWAPS: [(u8, u8); 12] = [
    (3, 0x48),
    (6, 0x35),
    (9, 0x0b),
    (0x0c, 0x10),
    (0x0d, 0x13),
    (0x11, 0x19),
    (0x15, 0x1b),
    (0x1c, 0x1e),
    (0x20, 0x23),
    (0x26, 0x29),
    (0x2c, 0x2f),
    (0x2e, 0x32),
];

pub const NAME_LEN_TABLE: [u8; 256] = build_table(&NAME_LEN_SWAPS);

pub fn name_len_table() -> &'static [u8; 256] {
    &NAME_LEN_TABLE
}

pub fn name_len_from_code(len_enc: u8) -> u8 {
    NAME_LEN_TABLE[0xffu8.wrapping_sub(len_enc) as usize]
}

pub fn name_len_code(name_len: u8) -> u8 {
    0xffu8.wrapping_sub(NAME_LEN_TABLE[name_len as usize])
}
