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

fn boot(case: &str) -> (Saves, Engine) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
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
    let engine = yu_host_switch::create_engine_at(
        &game,
        &saves.0,
        None,
        Some(ctx),
        false,
        yu_rt::HostLocalTime::new(2026, 11, 12, 12, 34, 20, 0),
    )
    .unwrap();
    (saves, engine)
}

#[test]
#[ignore = "requires local game data and a GPU adapter"]
fn capped_boot_matches_interpreter_at_every_yield() {
    let trace = |case, unfused| {
        let (_saves, mut engine) = boot(case);
        engine.set_unfused(unfused);
        engine.set_pump_cap(Some(200_000));
        let mut frames = Vec::new();
        for _ in 0..32 {
            engine.tick().unwrap();
            frames.push((
                engine.last_report().commands,
                engine.task_positions(),
                engine.command_hits().to_vec(),
            ));
        }
        assert!(engine.script_errors().is_empty());
        assert_eq!(engine.aot_stats().native_blocks, 0);
        frames
    };
    let expected = trace("budget-reference", true);
    assert!(expected.iter().any(|frame| frame.0 >= 200_000));
    for (i, (actual, reference)) in trace("budget", false).into_iter().zip(expected).enumerate() {
        assert_eq!(actual.0, reference.0, "frame {i} scheduled commands");
        assert!(actual.1 == reference.1, "frame {i} task positions");
        if actual.2 != reference.2 {
            let diff: Vec<_> = actual
                .2
                .iter()
                .zip(&reference.2)
                .enumerate()
                .filter(|(_, (a, b))| a != b)
                .take(12)
                .collect();
            panic!(
                "frame {i} opcode hits {diff:?} lengths {} / {}",
                actual.2.len(),
                reference.2.len()
            );
        }
    }
}

#[test]
#[ignore = "requires local game data, native AOT and a GPU adapter"]
fn native_profile_preserves_boot_and_accounts_for_each_interval() {
    let trace = |case, enabled, cap| {
        let (_saves, mut engine) = boot(case);
        engine.set_pump_cap(cap);
        if enabled {
            engine.set_native_profile(true);
            engine.enable_graphics_profile();
        }
        let mut frames = Vec::new();
        for _ in 0..32 {
            let before = engine.aot_stats();
            let prior_frame = engine.last_report().frame;
            engine.tick().unwrap();
            let after = engine.aot_stats();
            frames.push((
                engine.last_report().commands,
                engine.task_positions(),
                engine.command_hits().to_vec(),
                after,
            ));
            let report = engine.last_report();
            assert_eq!(report.graphics_host.is_some(), enabled);
            assert_eq!(report.pump_profile.is_some(), enabled);
            if let Some(pump) = &report.pump_profile {
                assert_eq!(
                    pump.scheduler.wait_checks,
                    pump.tasks_stepped + pump.scheduler.blocked
                );
                assert_eq!(u64::from(pump.logical_frames), report.frame - prior_frame);
                assert!(pump.scheduler.bursts >= pump.tasks_stepped);
                assert!(
                    (pump.scheduler.wait_check + pump.scheduler.execution).as_secs_f64() * 1000.0
                        <= report.pump_ms + 1e-6
                );
                if let Some(sound) = &pump.sound {
                    assert_eq!(sound["advance"].calls, 1);
                }
            }
            if let Some(profile) = &report.graphics_host {
                assert_eq!(profile["frame_start"].calls, report.frame - prior_frame);
                assert_eq!(profile["frame_end"].calls, report.frame - prior_frame);
                for (&name, v) in profile.iter() {
                    assert!(v.calls > 0);
                    if name != "numbered_cg" {
                        assert_eq!(v.calls, v.items);
                    }
                }
                assert!(
                    profile
                        .values()
                        .map(|v| v.elapsed.as_secs_f64())
                        .sum::<f64>()
                        * 1000.0
                        <= report.pump_ms + 1e-6
                );
            }
            let sample = engine.take_native_profile();
            assert_eq!(sample.is_some(), enabled);
            if let Some(profile) = sample {
                let blocks = after.native_blocks - before.native_blocks;
                let chains = after.native_chains - before.native_chains;
                assert_eq!(profile.blocks.values().sum::<u64>(), blocks);
                assert_eq!(profile.edges.values().sum::<u64>(), blocks - chains);
                assert_eq!(profile.exits.values().sum::<u64>(), chains);
                assert_eq!(profile.lengths.values().sum::<u64>(), chains);
                assert_eq!(
                    profile
                        .lengths
                        .iter()
                        .map(|(n, hits)| *n as u64 * hits)
                        .sum::<u64>(),
                    blocks
                );
                if cap.is_some() && engine.last_report().commands > 0 {
                    assert!(profile.capped_bursts > 0);
                }
            }
        }
        assert!(engine.script_errors().is_empty());
        let stats = engine.aot_stats();
        assert_eq!(stats.native_blocks > 0, cap.is_none());
        assert_eq!(stats.native_direct > 0, cap.is_none());
        assert_eq!(stats.native_indirect > 0, cap.is_none());
        assert_eq!(
            stats.native_indirect + stats.native_direct,
            stats.native_blocks + stats.native_guards
        );
        frames
    };
    for cap in [None, Some(200_000)] {
        let reference = trace("native-off", false, cap);
        let actual = trace("native-on", true, cap);
        for (i, (a, b)) in actual.iter().zip(reference).enumerate() {
            assert!(
                a == &b,
                "native profile changed execution at frame {i}, cap={cap:?}"
            );
        }
    }
}

#[derive(Default, Debug)]
struct Peak {
    nodes: usize,
    surfaces: usize,
    textures: usize,
    bytes: usize,
    frozen: usize,
    pooled: usize,
    created: u64,
    reused: u64,
    released: u64,
}

impl Peak {
    fn tick(&mut self, e: &mut Engine, frames: usize) {
        for _ in 0..frames {
            e.tick().unwrap();
            self.nodes = self.nodes.max(e.gfx_state().unwrap().logical_layer_count());
            let renderer = e.wgpu_renderer().unwrap();
            let inventory = renderer.texture_inventory();
            self.textures = self.textures.max(inventory.textures);
            self.bytes = self.bytes.max(inventory.bytes);
            self.frozen = self.frozen.max(inventory.frozen_versions);
            if e.last_report().rendered {
                let s = renderer.surface_stats();
                self.surfaces = self.surfaces.max(s.live_surfaces);
                self.pooled = self.pooled.max(s.pooled);
                self.created += s.created;
                self.reused += s.reused;
                self.released += s.released;
                assert!(s.pooled_bytes + s.pending_bytes <= 64 * 1024 * 1024);
                assert!(s.last_recycled <= s.retirement_completed);
                assert!(s.retirement_completed <= s.retirement_submitted);
                if s.released > 0 {
                    assert!(s.last_recycled > 0);
                }
            }
        }
        assert!(e.script_errors().is_empty());
    }
}

#[derive(Debug)]
struct Sample {
    nodes: usize,
    surfaces: usize,
    textures: usize,
    bytes: usize,
    owners: usize,
    frozen: usize,
    rss_kib: usize,
}

fn visible(e: &Engine, key: &str) -> usize {
    e.last_frame()
        .unwrap()
        .layers
        .iter()
        .filter(|l| l.visible && l.alpha > 0 && l.id.display().contains(key))
        .count()
}

fn sample(e: &Engine, cycle: usize, opened: bool) -> Sample {
    let config = visible(e, "ES.CONFIG.");
    let menu = visible(e, "ES.MENU.");
    assert!(
        if opened {
            config >= 10 && menu == 0
        } else {
            config == 0 && menu > 0
        },
        "cycle {cycle} frame {}: expected settings={opened}, config={config} menu={menu}",
        e.last_report().frame
    );
    resources(e, cycle, if opened { "settings" } else { "menu" })
}

fn resources(e: &Engine, cycle: usize, phase: &str) -> Sample {
    let r = e.wgpu_renderer().unwrap();
    r.context()
        .device
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .unwrap();
    assert!(out.status.success());
    let rss_kib = std::str::from_utf8(&out.stdout)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let gfx = e.gfx_state().unwrap();
    let s = r.surface_stats();
    let t = r.texture_inventory();
    let point = Sample {
        nodes: gfx.logical_layer_count(),
        surfaces: s.live_surfaces,
        textures: t.textures,
        bytes: t.bytes,
        owners: t.surface_owner_ids,
        frozen: t.frozen_versions,
        rss_kib,
    };
    eprintln!(
        "cycle={cycle} phase={phase} frame={} {point:?} hidden={} pool={}/{} registry={} \
         pending={}/{} completed/submitted={}/{} decoded={} cache={:?} uploads={}/{} asset_bytes={}",
        e.last_report().frame,
        gfx.hidden_leaf_count(),
        s.pooled,
        s.pooled_bytes,
        t.registered_versions,
        s.pending,
        s.pending_bytes,
        s.retirement_completed,
        s.retirement_submitted,
        e.textures_decoded(),
        e.texture_cache_bytes(),
        t.uploads,
        t.upload_bytes,
        t.asset_upload_bytes
    );
    point
}

fn check_window(exits: &[Sample]) {
    let mut growth = Vec::new();
    let mut check = |name, field: fn(&Sample) -> usize, percent| {
        let median = |samples: &[Sample]| {
            let mut values = samples.iter().map(field).collect::<Vec<_>>();
            values.sort_unstable();
            values[2]
        };
        let early = median(&exits[5..10]);
        let late = median(&exits[exits.len() - 5..]);
        eprintln!(
            "median {name} {early} -> {late} (through cycle {})",
            exits.len()
        );
        if late * 100 > early * percent {
            growth.push(name);
        }
    };
    check("nodes", |s| s.nodes, 100);
    check("surfaces", |s| s.surfaces, 100);
    check("textures", |s| s.textures, 100);
    check("bytes", |s| s.bytes, 100);
    check("owners", |s| s.owners, 100);
    check("frozen", |s| s.frozen, 100);
    check("rss_kib", |s| s.rss_kib, 105);
    if exits[5..]
        .windows(6)
        .any(|w| w.windows(2).all(|p| p[1].rss_kib > p[0].rss_kib))
    {
        eprintln!("RSS increased for five successive cycles; inspect per-cycle deltas");
    }
    assert!(growth.is_empty(), "resource growth: {growth:?}");
}

fn memory_summary(cycle: usize) {
    let output = std::process::Command::new("vmmap")
        .args(["-summary", &std::process::id().to_string()])
        .output()
        .expect("YU_PROFILE_RSS requires macOS vmmap");
    assert!(output.status.success(), "vmmap failed: {}", output.status);
    let summary = std::str::from_utf8(&output.stdout).unwrap();
    assert!(
        summary.contains("MALLOC ZONE"),
        "missing allocator statistics"
    );
    for line in summary.lines().filter(|line| {
        [
            "Physical footprint:",
            "IOAccelerator",
            "MALLOC ZONE",
            "TOTAL ",
        ]
        .iter()
        .any(|key| line.starts_with(key))
    }) {
        eprintln!("cycle={cycle} {line}");
    }
}

fn start_story(case: &str) -> (Saves, Engine) {
    let (saves, mut e) = boot(case);
    let mut warm = Peak::default();
    warm.tick(&mut e, 540);
    e.set_cursor(820, 405);
    for _ in 0..52 {
        warm.tick(&mut e, 2);
        e.set_input("MOUSE_L", true);
        warm.tick(&mut e, 1);
        e.set_input("MOUSE_L", false);
        warm.tick(&mut e, 7);
    }
    warm.tick(&mut e, 60);
    assert!(e.aot_stats().native > 0);
    (saves, e)
}

#[test]
#[ignore = "requires local game data, AOT, a GPU adapter and ps"]
fn settings_cycles() {
    let (_saves, mut e) = start_story("settings");
    let mut warm = Peak::default();
    assert!(e
        .call_task_at_label("es.IDBtnTask", b"ES.GAMEMAIN.BTN.MENU.ON")
        .unwrap());
    warm.tick(&mut e, 90);
    sample(&e, 0, false);
    let profile = std::env::var("YU_PROFILE_RSS").as_deref() == Ok("1");
    let cycles = if profile { 60 } else { 20 };
    let mut exits = Vec::with_capacity(cycles);
    for cycle in 1..=cycles {
        let mut peak = Peak::default();
        assert!(e
            .call_task_at_label("es.IDBtnTask", b"ES.MENU.BTN.CONFIG.ON")
            .unwrap());
        peak.tick(&mut e, 120);
        sample(&e, cycle, true);
        assert!(e
            .call_task_at_label("es.IDBtnTask", b"ES.CONFIG.BTN.BACK.ON")
            .unwrap());
        peak.tick(&mut e, 90);
        exits.push(sample(&e, cycle, false));
        if profile && matches!(cycle, 6 | 20 | 40 | 60) {
            memory_summary(cycle);
        }
        eprintln!("cycle={cycle} {peak:?}");
        if cycle > 1 {
            assert!(
                peak.created == 0 || peak.reused > 0,
                "settings reopened without surface reuse: {peak:?}"
            );
        }
    }
    check_window(&exits[..20]);
    if exits.len() > 20 {
        check_window(&exits);
    }
}

impl Peak {
    fn click(&mut self, e: &mut Engine, x: i64, y: i64, wait: usize) {
        e.set_cursor(x, y);
        self.tick(e, 2);
        e.set_input("MOUSE_L", true);
        self.tick(e, 1);
        e.set_input("MOUSE_L", false);
        self.tick(e, wait);
    }

    fn call(&mut self, e: &mut Engine, label: &[u8], frames: usize) {
        assert!(e.call_task_at_label("es.IDBtnTask", label).unwrap());
        self.tick(e, frames);
    }
}

fn scenario(e: &Engine) -> (u32, u32) {
    e.task_positions()
        .into_iter()
        .find(|(name, _, _)| name == "es.ScenarioScript")
        .map(|(_, s, p)| (s, p))
        .expect("live scenario")
}

fn expect_page(e: &Engine, expected: &str) {
    let pages = [
        "GAMEMAIN", "MENU", "SAVE", "SAVECONF", "LOAD", "LOADCONF", "CGMODE",
    ];
    let active: Vec<_> = pages
        .into_iter()
        .filter(|key| visible(e, &format!("ES.{key}.")) > 0)
        .collect();
    assert_eq!(active, [expected], "frame {}", e.last_report().frame);
}

#[test]
#[ignore = "requires local game data, AOT, a GPU adapter and ps"]
fn save_load_gallery_cycles() {
    let (saves, mut e) = start_story("gallery");
    let slot = saves.0.join("save00001.sd");
    let saved = scenario(&e);
    let text = e.debug_text_state().unwrap();
    assert!(!text.0.is_empty());
    expect_page(&e, "GAMEMAIN");
    resources(&e, 0, "story");
    let profile = std::env::var("YU_PROFILE_RSS").as_deref() == Ok("1");
    let mut exits = Vec::with_capacity(20);
    for cycle in 1..=20 {
        let mut peak = Peak::default();
        peak.call(&mut e, b"ES.GAMEMAIN.BTN.MENU.ON", 90);
        expect_page(&e, "MENU");
        peak.call(&mut e, b"ES.MENU.BTN.SAVE.ON", 90);
        expect_page(&e, "SAVE");
        let writes = e.save_snapshot().unwrap().save_calls;
        peak.click(&mut e, 130, 190, 52);
        if cycle > 1 {
            expect_page(&e, "SAVECONF");
            peak.click(&mut e, 410, 382, 127);
        } else {
            peak.tick(&mut e, 75);
        }
        expect_page(&e, "SAVE");
        assert!(slot.is_file() && e.save_snapshot().unwrap().save_calls > writes);
        resources(&e, cycle, "saved");
        peak.call(&mut e, b"ES.SAVE.BTN.BACK.ON", 90);
        expect_page(&e, "MENU");
        peak.call(&mut e, b"ES.MENU.BTN.BACK.ON", 90);
        expect_page(&e, "GAMEMAIN");
        for _ in 0..12 {
            peak.click(&mut e, 820, 405, 7);
        }
        peak.tick(&mut e, 60);
        assert_ne!(scenario(&e), saved);
        peak.call(&mut e, b"ES.GAMEMAIN.BTN.MENU.ON", 90);
        expect_page(&e, "MENU");
        peak.call(&mut e, b"ES.MENU.BTN.LOAD.ON", 90);
        expect_page(&e, "LOAD");
        peak.click(&mut e, 130, 190, 52);
        expect_page(&e, "LOADCONF");
        let reads = e.save_snapshot().unwrap().load_calls;
        peak.click(&mut e, 410, 382, 247);
        expect_page(&e, "GAMEMAIN");
        assert!(e.save_snapshot().unwrap().load_calls > reads);
        assert_eq!(scenario(&e), saved);
        assert!(e.debug_text_state().unwrap() == text);
        resources(&e, cycle, "loaded");
        peak.call(&mut e, b"ES.GAMEMAIN.BTN.CGMODE.ON", 120);
        expect_page(&e, "CGMODE");
        resources(&e, cycle, "gallery");
        peak.call(&mut e, b"ES.CGMODE.BTN.BACK.ON", 90);
        expect_page(&e, "GAMEMAIN");
        assert_eq!(scenario(&e), saved);
        exits.push(resources(&e, cycle, "exit"));
        if profile && matches!(cycle, 6 | 10 | 16 | 20) {
            memory_summary(cycle);
        }
        eprintln!("cycle={cycle} {peak:?}");
    }
    check_window(&exits);
}
