pub(crate) fn build_pack_474(entries: &[(&[u8], &[u8])]) -> Vec<u8> {
    let mut index = Vec::new();
    let mut record_starts = Vec::with_capacity(entries.len());
    for (name, _) in entries {
        record_starts.push(index.len());
        index.extend_from_slice(&yu_vfs::ypf::crc32(name).to_le_bytes());
        index.push(yu_vfs::ypf::name_len_code(name.len() as u8));
        index.extend(name.iter().map(|b| !*b));
        index.push(0);
        index.push(0);
        index.extend_from_slice(&0u32.to_le_bytes());
        index.extend_from_slice(&0u32.to_le_bytes());
        index.extend_from_slice(&0u32.to_le_bytes());
        index.extend_from_slice(&0u32.to_le_bytes());
    }
    let data_start = 0x20 + index.len();
    let mut data = Vec::new();
    let mut offset = data_start as u64;
    for (i, (_, bytes)) in entries.iter().enumerate() {
        let meta = record_starts[i] + 4 + 1 + entries[i].0.len();
        index[meta + 2..meta + 6].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
        index[meta + 6..meta + 10].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
        index[meta + 10..meta + 14].copy_from_slice(&(offset as u32).to_le_bytes());
        index[meta + 14..meta + 18].copy_from_slice(&yu_vfs::ypf::adler32(bytes).to_le_bytes());
        data.extend_from_slice(bytes);
        offset += bytes.len() as u64;
    }
    let mut out = Vec::with_capacity(data_start + data.len());
    out.extend_from_slice(b"YPF\0");
    out.extend_from_slice(&474u32.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    out.extend_from_slice(&(data_start as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    out.extend_from_slice(&index);
    out.extend_from_slice(&data);
    out
}
