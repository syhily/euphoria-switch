#![allow(clippy::unwrap_used)]

pub mod evidence;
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
