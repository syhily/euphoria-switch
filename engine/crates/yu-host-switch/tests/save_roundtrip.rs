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

fn reference_size4_half(scene: &yu_render::core::Surface) -> yu_render::core::Surface {
    let width = scene.width / 2;
    let height = scene.height / 2;
    let sample = |x: u32, y: u32, channel: usize| {
        u32::from(scene.rgba[((y * scene.width + x) * 4) as usize + channel])
    };
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            for channel in 0..4 {
                let left =
                    (sample(2 * x, 2 * y, channel) + sample(2 * x, 2 * y + 1, channel) + 1) / 2;
                let right =
                    (sample(2 * x + 1, 2 * y, channel) + sample(2 * x + 1, 2 * y + 1, channel) + 1)
                        / 2;
                rgba.push(((left + right + 1) / 2) as u8);
            }
        }
    }
    yu_render::core::Surface {
        width,
        height,
        rgba,
    }
}

fn reference_size2_threaded(
    scene: &yu_render::core::Surface,
    width: u32,
    height: u32,
) -> yu_render::core::Surface {
    let axis = |source: u32, output: u32, index: u32| {
        let rx = i64::from(source - 1) * 100;
        let den = if output == 1 {
            100
        } else {
            i64::from(output - 1) * 100
        };
        let mapped = rx * i64::from(index * 256) / den;
        ((mapped >> 8) as u32, (mapped & 255) as u32)
    };
    let sample = |x: u32, y: u32, channel: usize| {
        if x >= scene.width || y >= scene.height {
            return 0u64;
        }
        u64::from(scene.rgba[((y * scene.width + x) * 4) as usize + channel])
    };
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        let (iy, fy) = axis(scene.height, height, y);
        for x in 0..width {
            let (ix, fx) = axis(scene.width, width, x);
            for channel in 0..4 {
                let top = sample(ix, iy, channel) * u64::from(256 - fx)
                    + sample(ix + 1, iy, channel) * u64::from(fx);
                let bottom = sample(ix, iy + 1, channel) * u64::from(256 - fx)
                    + sample(ix + 1, iy + 1, channel) * u64::from(fx);
                rgba.push(
                    (top * u64::from(256 - fy) / 65536 + bottom * u64::from(fy) / 65536) as u8,
                );
            }
        }
    }
    yu_render::core::Surface {
        width,
        height,
        rgba,
    }
}

fn check_thumbnail(raw: &[u8], scene: &yu_render::core::Surface) {
    let word = |i| u32::from_le_bytes(raw[i..i + 4].try_into().unwrap());
    let descriptor_len = word(0) as usize;
    let wh_offset = match descriptor_len {
        0x600 => 0x70,
        0x640 => 0x78,
        other => panic!("unexpected thumbnail descriptor length {other:#x}"),
    };
    assert_eq!(word(4), 112 * 84 * 4);
    assert_eq!((word(8 + wh_offset), word(8 + wh_offset + 4)), (112, 84));
    assert_eq!((scene.width, scene.height), (1024, 768));
    let pixels = &raw[8 + descriptor_len..];
    assert_eq!(pixels.len(), 112 * 84 * 4);
    assert!(
        pixels.chunks_exact(4).any(|px| px != &pixels[..4]),
        "blank thumbnail"
    );

    let mut reduced = reference_size4_half(scene);
    reduced = reference_size4_half(&reduced);
    reduced = reference_size4_half(&reduced);
    assert_eq!((reduced.width, reduced.height), (128, 96));
    let expected = reference_size2_threaded(&reduced, 112, 84);
    for (i, (bgra, rgba)) in pixels
        .chunks_exact(4)
        .zip(expected.rgba.chunks_exact(4))
        .enumerate()
    {
        assert_eq!(
            [bgra[2], bgra[1], bgra[0], bgra[3]],
            [rgba[0], rgba[1], rgba[2], rgba[3]],
            "DNO 3 thumbnail ({}, {})",
            i % 112,
            i / 112
        );
    }
}

#[test]
#[ignore = "requires local game data and a GPU adapter; AOT is optional"]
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
        let mut e =
            yu_host_switch::create_engine_with_gpu(&game, &saves.0, Some(ctx.clone()), false)
                .unwrap();
        tick(&mut e, 540);
        advance(&mut e, 53);
        let stats = e.aot_stats();
        if option_env!("YU_AOT_RS").is_some() {
            assert!(stats.native > 0 && stats.native_chains > 0);
            assert!(stats.native_blocks > stats.native_chains);
        } else {
            assert_eq!(stats.native, 0);
            assert_eq!(stats.native_chains, 0);
        }
        assert_eq!(
            stats.logical_commands(),
            e.command_hits().iter().sum::<u64>()
        );
        e
    };
    let mut e = boot();
    let saved = scenario(&e);
    let text = e.debug_text_state().unwrap();
    assert!(!text.0.is_empty());
    e.gfx_state()
        .unwrap()
        .watch_screen_copy(yu_gfx::LayerId::new(b":/W0/SLTEMP"));
    assert!(e
        .call_task_at_label("es.IDBtnTask", b"ES.GAMEMAIN.BTN.MENU.ON")
        .unwrap());
    tick(&mut e, 1);
    let frozen = e
        .gfx_state()
        .unwrap()
        .take_screen_copy()
        .expect("command-time save scene before menu overlay");
    let scene = yu_render::core::Surface::from_frozen(&frozen);
    drop(frozen);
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
    if option_env!("YU_AOT_RS").is_some() {
        assert!(e.aot_stats().native > native);
    } else {
        assert_eq!(e.aot_stats().native, 0);
    }
    assert!(e.script_errors().is_empty());
    assert!(std::fs::read(player).unwrap() == bytes);
}
