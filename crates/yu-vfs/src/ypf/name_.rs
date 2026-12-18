use super::*;

pub fn name_len_table(_version: u32) -> &'static [u8; 256] {
    &NAME_LEN_TABLE_00
}

pub fn name_len_from_code(len_enc: u8, version: u32) -> u8 {
    name_len_table(version)[((0xffu16 - len_enc as u16) & 0xff) as usize]
}

pub fn name_len_code(name_len: u8, version: u32) -> u8 {
    0xffu8.wrapping_sub(name_len_table(version)[name_len as usize])
}
