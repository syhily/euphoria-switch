use std::path::Path;
use std::path::PathBuf;

use yu_engine::project::*;
use yu_vfs::DataSource;
use yu_vfs::LookupKey;
use yu_vfs::ypf::murmur2;
use yu_vfs::ypf::name_len_code;

mod preferred_pack_overrides_base_tests;
mod update_packs_enumerate_in_tests;
fn temp_root(tag: &str) -> PathBuf {
    let base = std::env::var_os("YURIS_TEST_TMP")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp"));
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = base.join(format!("yu-cli-{tag}-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("create_dir_all({}) failed: {e}", dir.display()));
    dir
}

fn write_pack(path: &Path, entries: &[(&[u8], &[u8])]) {
    write_pack_ex(path, entries, false);
}

fn write_pack_ex(path: &Path, entries: &[(&[u8], &[u8])], stale_hash: bool) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    let mut index = Vec::new();
    let mut record_starts = Vec::with_capacity(entries.len());
    for (name, _) in entries {
        record_starts.push(index.len());
        index.extend_from_slice(&murmur2(name, 0).to_le_bytes());
        index.push(name_len_code(name.len() as u8, 495));
        index.extend(name.iter().map(|b| !*b));
        index.push(0);

        index.push(0);

        index.extend_from_slice(&0u32.to_le_bytes());

        index.extend_from_slice(&0u32.to_le_bytes());

        index.extend_from_slice(&0u32.to_le_bytes());

        index.extend_from_slice(&0u32.to_le_bytes());

        index.extend_from_slice(&0u32.to_le_bytes());
    }
    let data_start = 0x20 + index.len();
    let mut data = Vec::new();
    let mut offset = data_start as u64;
    for (i, (name, bytes)) in entries.iter().enumerate() {
        let meta = record_starts[i] + 4 + 1 + name.len();
        index[meta + 2..meta + 6].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
        index[meta + 6..meta + 10].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
        index[meta + 10..meta + 14].copy_from_slice(&(offset as u32).to_le_bytes());
        let hash = if stale_hash { 0 } else { murmur2(bytes, 0) };
        index[meta + 18..meta + 22].copy_from_slice(&hash.to_le_bytes());
        data.extend_from_slice(bytes);
        offset += bytes.len() as u64;
    }
    let mut out = Vec::with_capacity(data_start + data.len());
    out.extend_from_slice(b"YPF\0");
    out.extend_from_slice(&495u32.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    out.extend_from_slice(&(data_start as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    out.extend_from_slice(&index);
    out.extend_from_slice(&data);
    std::fs::write(path, out).unwrap();
}

fn lookup(source: &dyn DataSource, raw: &[u8]) -> Vec<u8> {
    source
        .open(&LookupKey::new(raw, CODEC).unwrap())
        .unwrap_or_else(|d| panic!("open {:?} failed: {d}", String::from_utf8_lossy(raw)))
}
