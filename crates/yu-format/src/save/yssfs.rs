pub const LEN: usize = 0x80;

pub const SAVE_PATH_TYPE_OFFSET: usize = 0x54;

#[must_use]
pub fn save_path_type(buf: &[u8]) -> u32 {
    let Some(cell) = buf.get(SAVE_PATH_TYPE_OFFSET..SAVE_PATH_TYPE_OFFSET + 4) else {
        return 0;
    };
    match u32::from_le_bytes([cell[0], cell[1], cell[2], cell[3]]) {
        v @ 0..=3 => v,
        _ => 0,
    }
}
