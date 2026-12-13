#![cfg(feature = "desktop-smoke")]

mod common;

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

fn check_thumbnail(raw: &[u8], scene: &yu_render::core::Surface) {
    let word = |i| u32::from_le_bytes(raw[i..i + 4].try_into().unwrap());
    assert_eq!((word(0), word(4)), (1600, 112 * 84 * 4));
    assert_eq!((word(8 + 0x78), word(8 + 0x7c)), (112, 84));
    assert_eq!((scene.width, scene.height), (1024, 768));
    let pixels = &raw[1608..];
    assert_eq!(pixels.len(), 112 * 84 * 4);
    assert!(pixels.chunks_exact(4).any(|px| px != &pixels[..4]), "blank thumbnail");
    for (i, bgra) in pixels.chunks_exact(4).enumerate() {
        // 1024:112 and 768:84 both reduce to 64:7. Pixel centres lie on a 1/14 grid.
        let axis = |n: usize| {
            let p = (2 * n + 1) * 64 - 7;
            (p / 14, p % 14)
        };
        let (x, tx) = axis(i % 112);
        let (y, ty) = axis(i / 112);
        let sample = |dx: usize, dy: usize, c: usize| scene.rgba[((y + dy) * 1024 + x + dx) * 4 + c] as usize;
        for (c, &byte) in [bgra[2], bgra[1], bgra[0], bgra[3]].iter().enumerate() {
            let weighted = sample(0, 0, c) * (14 - tx) * (14 - ty)
                + sample(1, 0, c) * tx * (14 - ty)
                + sample(0, 1, c) * (14 - tx) * ty
                + sample(1, 1, c) * tx * ty;
            let expected = if c == 3 { 255 } else { ((weighted + 98) / 196) as u8 };
            let half_step = c != 3 && weighted % 196 == 98 && byte == expected - 1;
            assert!(
                byte == expected || half_step,
                "DNO 3 thumbnail ({}, {}), channel {c}: got {byte}, expected {expected}, numerator {weighted}/196",
                i % 112,
                i / 112
            );
        }
    }
}

#[test]
#[ignore = "requires local game data, AOT and a GPU adapter"]
fn save_restart_and_continue() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .unwrap();
    let game = common::game_root(&root);
    let path = root.join(format!("target/save-smoke-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let saves = Saves(path);
    let ctx = GpuContext::new(&DeviceOptions {
        backends: Some(wgpu::Backends::GL | wgpu::Backends::METAL),
        ..Default::default()
    })
    .unwrap();
    let boot = || {
        let mut e = yu_host_switch::create_engine_with_gpu(&game, &saves.0, Some(ctx.clone()), false).unwrap();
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
    assert!(e
        .call_task_at_label("es.IDBtnTask", b"ES.GAMEMAIN.BTN.MENU.ON")
        .unwrap());
    tick(&mut e, 1);
    let scene_id = e
        .last_frame()
        .unwrap()
        .passes
        .iter()
        .flat_map(|pass| &pass.ops)
        .find_map(|op| match op {
            yu_gfx::Op::Copy(copy)
                if copy.source.is_screen()
                    && copy.dest.as_bytes() == b":/W0/SLTEMP_"
                    && copy.region == yu_gfx::CopyRegion::Full =>
            {
                Some(copy.id)
            }
            _ => None,
        })
        .expect("full resolution save scene before the menu overlay");
    let scene = e
        .wgpu_renderer_mut()
        .unwrap()
        .read_snapshot(scene_id)
        .expect("frozen save scene");
    tick(&mut e, 89);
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
        container
            .entry(3)
            .is_some_and(|entry| entry.btype == 1 && entry.ulen > 0),
        "missing thumbnail"
    );
    for entry in &container.entries {
        let raw = entry.decompress(SLOT.as_bytes()).unwrap();
        assert_eq!(raw.len(), entry.ulen as usize);
        if entry.btype == 1 && entry.dno == 3 {
            check_thumbnail(&raw, &scene);
        }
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
