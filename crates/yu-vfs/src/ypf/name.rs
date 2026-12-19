use crate::ypf::hash::build_table;

pub(super) const NAME_LEN_SWAPS_00: [(u8, u8); 12] = [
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

pub const NAME_LEN_TABLE_00: [u8; 256] = build_table(&NAME_LEN_SWAPS_00);

pub(super) const NAME_LEN_SWAPS_04: [(u8, u8); 10] = [
    (0x0c, 0x10),
    (0x11, 0x19),
    (0x1c, 0x1e),
    (0x09, 0x0b),
    (0x0d, 0x13),
    (0x15, 0x1b),
    (0x20, 0x23),
    (0x26, 0x29),
    (0x2c, 0x2f),
    (0x2e, 0x32),
];

pub(super) const NAME_LEN_SWAPS_10: [(u8, u8); 7] = [
    (0x09, 0x0b),
    (0x0d, 0x13),
    (0x15, 0x1b),
    (0x20, 0x23),
    (0x26, 0x29),
    (0x2c, 0x2f),
    (0x2e, 0x32),
];

pub const NAME_LEN_TABLE_04: [u8; 256] = build_table(&NAME_LEN_SWAPS_04);

pub const NAME_LEN_TABLE_10: [u8; 256] = build_table(&NAME_LEN_SWAPS_10);

pub(super) const NAME_LEN_SWAPS_V500: [(u8, u8); 12] = [
    (3, 0x0a),
    (6, 0x35),
    (9, 0x0b),
    (0x0c, 0x10),
    (0x0d, 0x13),
    (0x11, 0x18),
    (0x15, 0x1b),
    (0x1c, 0x1e),
    (0x20, 0x23),
    (0x26, 0x29),
    (0x2c, 0x2f),
    (0x2e, 0x14),
];

pub(super) const NAME_LEN_TABLE_V500: [u8; 256] = build_table(&NAME_LEN_SWAPS_V500);

pub fn name_len_table(_version: u32) -> &'static [u8; 256] {
    &NAME_LEN_TABLE_00
}
pub fn name_len_from_code(len_enc: u8, version: u32) -> u8 {
    name_len_table(version)[((0xffu16 - len_enc as u16) & 0xff) as usize]
}
pub fn name_len_code(name_len: u8, version: u32) -> u8 {
    0xffu8.wrapping_sub(name_len_table(version)[name_len as usize])
}
