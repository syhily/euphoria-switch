#[must_use]
pub fn crc32(data: &[u8]) -> u32 {
    yu_format::key::crc32(data)
}
