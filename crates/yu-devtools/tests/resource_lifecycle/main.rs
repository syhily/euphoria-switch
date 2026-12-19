#[path = "../common/mod.rs"]
mod common;

use std::path::Path;
use std::path::PathBuf;

use yu_engine::engine::Engine;
use yu_render::wgpu::DeviceOptions;
use yu_render::wgpu::GpuContext;

mod capped_boot_matches_interpreter_tests;
mod save_load_gallery_cycles_tests;
mod settings_cycles_tests;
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
    let path = root.join(format!("target/lifecycle-{case}-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let saves = Saves(path);
    let ctx = GpuContext::new(&DeviceOptions {
        backends: Some(wgpu::Backends::GL | wgpu::Backends::METAL),
        ..Default::default()
    })
    .unwrap();
    let engine = yu_host::create_engine_at(
        &game,
        &saves.0,
        None,
        Some(ctx),
        false,
        yu_vm::HostLocalTime::new(2026, 11, 12, 12, 34, 20, 0),
    )
    .unwrap();
    (saves, engine)
}
