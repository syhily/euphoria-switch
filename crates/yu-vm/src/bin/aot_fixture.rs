#![allow(clippy::unwrap_used)]

fn main() -> Result<(), String> {
    let root = std::path::PathBuf::from(std::env::args_os().nth(1).ok_or("usage: aot-fixture OUT_GAME_DIR")?);
    yu_test_support::synthetic::write_aot_fixture(&root)
}
