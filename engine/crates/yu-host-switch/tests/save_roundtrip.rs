#![cfg(feature = "desktop-smoke")]

use std::path::{Path, PathBuf};
use yu_engine::engine::Engine;
use yu_render::wgpu::{DeviceOptions, GpuContext};

struct Saves(PathBuf);
impl Drop for Saves {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn tick(e: &mut Engine, n: usize) {
    for _ in 0..n {
        e.tick().expect("game frame");
    }
}

fn click(e: &mut Engine, x: i64, y: i64) {
    e.set_cursor(x, y);
    tick(e, 2);
    e.set_input("MOUSE_L", true);
    tick(e, 1);
    e.set_input("MOUSE_L", false);
    tick(e, 7);
}

fn call(e: &mut Engine, label: &[u8]) {
    assert!(e.call_task_at_label("es.IDBtnTask", label).unwrap());
    tick(e, 90);
}

fn scenario(e: &Engine) -> (u32, u32) {
    e.task_positions()
        .into_iter()
        .find(|(name, _, _)| name == "es.ScenarioScript")
        .map(|(_, s, p)| (s, p))
        .expect("live scenario")
}

fn advance(e: &mut Engine, clicks: usize) {
    for _ in 0..clicks {
        click(e, 820, 405);
    }
    tick(e, 60);
}

#[test]
#[ignore = "requires local game data, AOT and a GPU adapter"]
fn save_restart_and_continue() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .unwrap();
    let path = root.join(format!("target/save-smoke-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let saves = Saves(path);
    let ctx = GpuContext::new(&DeviceOptions {
        backends: Some(wgpu::Backends::GL | wgpu::Backends::METAL),
        ..Default::default()
    })
    .unwrap();
    let boot = || {
        let mut e =
            yu_host_switch::create_engine_with_gpu(&root.join("game"), &saves.0, Some(ctx.clone()), false).unwrap();
        tick(&mut e, 540);
        advance(&mut e, 52);
        let stats = e.aot_stats();
        assert!(stats.native > 0 && stats.native_chains > 0);
        assert!(stats.native_blocks > stats.native_chains);
        assert_eq!(stats.logical_commands(), e.command_hits().iter().sum::<u64>());
        e
    };
    let mut e = boot();
    let saved = scenario(&e);
    let text = e.debug_text_state().unwrap();
    assert!(!text.0.is_empty());
    call(&mut e, b"ES.GAMEMAIN.BTN.MENU.ON");
    call(&mut e, b"ES.MENU.BTN.SAVE.ON");
    const SLOT: &str = "save00001.sd";
    let player = saves.0.join(SLOT);
    assert!(!player.exists());
    click(&mut e, 130, 190);
    tick(&mut e, 120);
    assert!(e.script_errors().is_empty());
    drop(e);

    let bytes = std::fs::read(&player).expect("first player slot on disk");
    let container = yu_format::yssd::YssdSave::parse(&bytes, SLOT.as_bytes()).unwrap();
    assert!(
        container.entries.iter().any(|entry| entry.btype == 1 && entry.ulen > 0),
        "missing thumbnail"
    );
    for entry in &container.entries {
        let raw = entry.decompress(SLOT.as_bytes()).unwrap();
        assert_eq!(raw.len(), entry.ulen as usize);
    }

    let mut e = boot();
    let snapshot = e.save_snapshot().unwrap();
    let slot = snapshot
        .slots
        .iter()
        .find(|s| s.name == SLOT)
        .expect("player slot after restart");
    assert_eq!(slot.blocks as usize, container.entries.len());
    assert_eq!(slot.size, bytes.len() as u64);
    advance(&mut e, 12);
    assert_ne!(scenario(&e), saved);
    assert!(e.debug_text_state().unwrap() != text);
    call(&mut e, b"ES.GAMEMAIN.BTN.MENU.ON");
    call(&mut e, b"ES.MENU.BTN.LOAD.ON");
    let reads = e.save_snapshot().unwrap().load_calls;
    click(&mut e, 130, 190);
    tick(&mut e, 45);
    click(&mut e, 410, 382);
    tick(&mut e, 240);
    assert!(e.save_snapshot().unwrap().load_calls > reads);
    assert_eq!(scenario(&e), saved);
    assert!(
        e.debug_text_state().unwrap() == text,
        "dialogue and flags must match the saved state"
    );
    let native = e.aot_stats().native;
    advance(&mut e, 12);
    let resumed = scenario(&e);
    assert_eq!(resumed.0, saved.0);
    assert!(resumed.1 > saved.1);
    assert!(e.aot_stats().native > native);
    assert!(e.script_errors().is_empty());
    assert!(std::fs::read(player).unwrap() == bytes);
}
