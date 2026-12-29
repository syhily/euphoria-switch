#![allow(clippy::unwrap_used)]

pub mod evidence;
pub mod pack;
pub mod soft;
pub mod synthetic;
mod synthetic_tables;

#[macro_export]
macro_rules! evidence {
    ($name:literal) => {
        $crate::evidence::rows(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../reverse/evidence/",
            $name
        )))
    };
}

#[macro_export]
macro_rules! repo_str {
    ($name:literal) => {
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../", $name))
    };
}

#[macro_export]
macro_rules! repo_bytes {
    ($name:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../", $name))
    };
}

pub fn game_root(repo: &std::path::Path) -> std::path::PathBuf {
    let Some(path) = std::env::var_os("YU_SMOKE_GAME") else {
        return repo.join("game");
    };
    let path = repo.join(path);
    assert!(
        path.join("pac/bn.ypf").is_file(),
        "YU_SMOKE_GAME: missing pac/bn.ypf in {}",
        path.display()
    );
    path
}

#[macro_export]
macro_rules! evidence_json {
    ($name:literal) => {
        $crate::evidence::parse_json(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../reverse/evidence/",
            $name
        )))
    };
}

#[macro_export]
macro_rules! repo_json {
    ($name:literal) => {
        $crate::evidence::parse_json($crate::repo_str!($name))
    };
}

pub fn encrypt_segments(segs: &yu_format::script::ystb::Segments, version: u32, key: &[u8; 4]) -> Vec<u8> {
    let size = [
        0x20usize,
        segs.inst.len(),
        segs.args_index.len(),
        segs.args_data.len(),
        segs.line_numbers.len(),
        segs.trailing.len(),
    ]
    .into_iter()
    .fold(0usize, usize::saturating_add);
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(b"YSTB");
    out.extend_from_slice(&version.to_le_bytes());
    out.extend_from_slice(&segs.count.to_le_bytes());
    out.extend_from_slice(&(segs.inst.len() as u32).to_le_bytes());
    out.extend_from_slice(&(segs.args_index.len() as u32).to_le_bytes());
    out.extend_from_slice(&(segs.args_data.len() as u32).to_le_bytes());
    out.extend_from_slice(&(segs.line_numbers.len() as u32).to_le_bytes());
    out.extend_from_slice(&segs.tail_word.to_le_bytes());
    for seg in [&segs.inst, &segs.args_index, &segs.args_data, &segs.line_numbers] {
        let mut copy = seg.clone();
        yu_format::key::xor_segment(&mut copy, key);
        out.extend_from_slice(&copy);
    }
    out.extend_from_slice(&segs.trailing);
    out
}
