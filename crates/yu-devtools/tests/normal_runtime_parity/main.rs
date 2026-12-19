#[path = "../common/mod.rs"]
mod common;

use std::path::Path;
use std::path::PathBuf;

use yu_engine::engine::Engine;

mod minus_escape_toggles_the_tests;
mod normal_runtime_soft_save_load_tests;
struct Saves(PathBuf);

impl Drop for Saves {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn boot(case: &str) -> (Saves, Engine) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let game = common::game_root(&root);
    let path = root.join(format!("target/normal-runtime-{case}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    let saves = Saves(path);
    let engine = yu_host::create_engine_at(
        &game,
        &saves.0,
        None,
        None,
        false,
        yu_vm::HostLocalTime::new(2026, 11, 12, 12, 34, 20, 0),
    )
    .unwrap();
    (saves, engine)
}

fn ticks(e: &mut Engine, frames: usize) {
    for _ in 0..frames {
        e.tick().unwrap();
    }
    assert!(e.script_errors().is_empty(), "{:?}", e.script_errors());
}

fn click(e: &mut Engine, x: i64, y: i64, wait: usize) {
    e.set_cursor(x, y);
    ticks(e, 2);
    e.set_input("MOUSE_L", true);
    ticks(e, 1);
    e.set_input("MOUSE_L", false);
    ticks(e, wait);
}

fn call(e: &mut Engine, label: &[u8], frames: usize) {
    assert!(e.call_task_at_label("es.IDBtnTask", label).unwrap(), "{label:?}");
    ticks(e, frames);
}
