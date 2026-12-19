use std::path::Path;
use std::path::PathBuf;

use yu_engine::engine::Engine;
use yu_render::wgpu::DeviceOptions;
use yu_render::wgpu::GpuContext;

pub(crate) struct Saves(pub(crate) PathBuf);

impl Drop for Saves {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn boot(case: &str) -> (Saves, Engine) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let game = yu_test_support::game_root(&root);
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
        yu_model::clock::HostLocalTime::new(2026, 11, 12, 12, 34, 20, 0),
    )
    .unwrap();
    (saves, engine)
}

#[derive(Default, Debug)]
pub(crate) struct Peak {
    pub(crate) nodes: usize,
    pub(crate) surfaces: usize,
    pub(crate) textures: usize,
    pub(crate) bytes: usize,
    pub(crate) frozen: usize,
    pub(crate) pooled: usize,
    pub(crate) created: u64,
    pub(crate) reused: u64,
    pub(crate) released: u64,
}

impl Peak {
    pub(crate) fn tick(&mut self, e: &mut Engine, frames: usize) {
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
pub(crate) struct Sample {
    pub nodes: usize,
    pub surfaces: usize,
    pub textures: usize,
    pub bytes: usize,
    pub owners: usize,
    pub frozen: usize,
    pub rss_kib: usize,
}

pub(crate) fn visible(e: &Engine, key: &str) -> usize {
    e.last_frame()
        .unwrap()
        .layers
        .iter()
        .filter(|l| l.visible && l.alpha > 0 && l.id.display().contains(key))
        .count()
}

pub(crate) fn sample(e: &Engine, cycle: usize, opened: bool) -> Sample {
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

pub(crate) fn resources(e: &Engine, cycle: usize, phase: &str) -> Sample {
    let r = e.wgpu_renderer().unwrap();
    r.context().device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .unwrap();
    assert!(out.status.success());
    let rss_kib = std::str::from_utf8(&out.stdout).unwrap().trim().parse().unwrap();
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

pub(crate) fn check_window(exits: &[Sample]) {
    let mut growth = Vec::new();
    let mut check = |name, field: fn(&Sample) -> usize, percent| {
        let median = |samples: &[Sample]| {
            let mut values = samples.iter().map(field).collect::<Vec<_>>();
            values.sort_unstable();
            values[2]
        };
        let early = median(&exits[5..10]);
        let late = median(&exits[exits.len() - 5..]);
        eprintln!("median {name} {early} -> {late} (through cycle {})", exits.len());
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

pub(crate) fn memory_summary(cycle: usize) {
    let output = std::process::Command::new("vmmap")
        .args(["-summary", &std::process::id().to_string()])
        .output()
        .expect("YU_PROFILE_RSS requires macOS vmmap");
    assert!(output.status.success(), "vmmap failed: {}", output.status);
    let summary = std::str::from_utf8(&output.stdout).unwrap();
    assert!(summary.contains("MALLOC ZONE"), "missing allocator statistics");
    for line in summary.lines().filter(|line| {
        ["Physical footprint:", "IOAccelerator", "MALLOC ZONE", "TOTAL "]
            .iter()
            .any(|key| line.starts_with(key))
    }) {
        eprintln!("cycle={cycle} {line}");
    }
}

pub(crate) fn start_story(case: &str) -> (Saves, Engine) {
    let (saves, mut e) = boot(case);
    let mut warm = Peak::default();
    warm.tick(&mut e, 540);
    e.set_cursor(820, 405);
    for _ in 0..53 {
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

impl Peak {
    pub(crate) fn click(&mut self, e: &mut Engine, x: i64, y: i64, wait: usize) {
        e.set_cursor(x, y);
        self.tick(e, 2);
        e.set_input("MOUSE_L", true);
        self.tick(e, 1);
        e.set_input("MOUSE_L", false);
        self.tick(e, wait);
    }

    pub(crate) fn call(&mut self, e: &mut Engine, label: &[u8], frames: usize) {
        assert!(e.call_task_at_label("es.IDBtnTask", label).unwrap());
        self.tick(e, frames);
    }
}

pub(crate) fn scenario(e: &Engine) -> (u32, u32) {
    e.task_positions()
        .into_iter()
        .find(|(name, _, _)| name == "es.ScenarioScript")
        .map(|(_, s, p)| (s, p))
        .expect("live scenario")
}

pub(crate) fn expect_page(e: &Engine, expected: &str) {
    let pages = ["GAMEMAIN", "MENU", "SAVE", "SAVECONF", "LOAD", "LOADCONF", "CGMODE"];
    let active: Vec<_> = pages
        .into_iter()
        .filter(|key| visible(e, &format!("ES.{key}.")) > 0)
        .collect();
    assert_eq!(active, [expected], "frame {}", e.last_report().frame);
}
