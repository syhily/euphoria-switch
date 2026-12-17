#![cfg(feature = "desktop-smoke")]

mod common;

use std::path::{Path, PathBuf};
use yu_engine::engine::Engine;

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
    let path = root.join(format!(
        "target/normal-runtime-{case}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    let saves = Saves(path);
    let engine = yu_host_switch::create_engine_at(
        &game,
        &saves.0,
        None,
        None,
        false,
        yu_rt::HostLocalTime::new(2026, 11, 12, 12, 34, 20, 0),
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
    assert!(
        e.call_task_at_label("es.IDBtnTask", label).unwrap(),
        "{label:?}"
    );
    ticks(e, frames);
}

#[test]
#[ignore = "requires local game data"]
fn normal_runtime_soft_save_load_roundtrip() {
    let (saves, mut e) = boot("save-load");
    ticks(&mut e, 540);
    e.set_cursor(820, 405);
    for _ in 0..53 {
        ticks(&mut e, 2);
        e.set_input("MOUSE_L", true);
        ticks(&mut e, 1);
        e.set_input("MOUSE_L", false);
        ticks(&mut e, 7);
    }
    ticks(&mut e, 60);
    let before_layers = e.gfx_state().unwrap().logical_layer_count();
    assert!(before_layers > 0);
    call(&mut e, b"ES.GAMEMAIN.BTN.MENU.ON", 90);
    call(&mut e, b"ES.MENU.BTN.SAVE.ON", 90);
    let saves_before = e.save_snapshot().unwrap().save_calls;
    click(&mut e, 130, 190, 140);
    let slot = saves.0.join("save00001.sd");
    assert!(slot.is_file(), "save slot file was not written");
    assert!(e.save_snapshot().unwrap().save_calls > saves_before);
    call(&mut e, b"ES.SAVE.BTN.BACK.ON", 90);
    call(&mut e, b"ES.MENU.BTN.BACK.ON", 90);
    for _ in 0..6 {
        click(&mut e, 820, 405, 7);
    }
    ticks(&mut e, 60);
    call(&mut e, b"ES.GAMEMAIN.BTN.MENU.ON", 90);
    call(&mut e, b"ES.MENU.BTN.LOAD.ON", 90);
    let loads_before = e.save_snapshot().unwrap().load_calls;
    click(&mut e, 130, 190, 55);
    click(&mut e, 410, 382, 260);
    assert!(e.save_snapshot().unwrap().load_calls > loads_before);
    assert!(e.script_errors().is_empty(), "{:?}", e.script_errors());
    let after_layers = e.gfx_state().unwrap().logical_layer_count();
    assert!(after_layers > 0);
    let (resident_bytes, _evicted) = e.texture_cache_bytes();
    assert!(e.textures_cached() > 0 && resident_bytes > 0);
}

#[test]
#[ignore = "requires local game data"]
fn normal_runtime_prefetch_title_settles_without_trace_or_preload() {
    let (saves, mut e) = boot("prefetch-title");
    ticks(&mut e, 540);
    {
        let gfx = e.gfx_state().unwrap();
        assert!(
            gfx.images().is_empty(),
            "deferred image operations remain after title settle: {:?}",
            gfx.images().len()
        );
        assert!(gfx.logical_layer_count() > 0);
    }
    let (resident_bytes, _evicted) = e.texture_cache_bytes();
    assert!(resident_bytes > 0);
    assert!(e.script_errors().is_empty(), "{:?}", e.script_errors());
    call(&mut e, b"ES.TITLE.BTN.CONFIG.ON", 120);
    ticks(&mut e, 60);
    {
        let gfx = e.gfx_state().unwrap();
        assert!(gfx.logical_layer_count() > 0);
        assert!(!gfx.layer_snapshot().is_empty());
    }
    assert!(e.script_errors().is_empty(), "{:?}", e.script_errors());
    let _ = saves;
}

#[test]
#[ignore = "requires local game data"]
fn fixed_seed_randomized_title_navigation_search() {
    const SEED: u64 = 0x1234_5678_9abc_def0;
    let (saves, mut e) = boot("random-search");
    ticks(&mut e, 540);
    let mut seed = SEED;
    let mut opened = false;
    let tabs = [(240, 45), (392, 45), (548, 45), (724, 45)];
    for step in 0..24 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let pick = seed % 100;
        if !opened && pick < 35 {
            if e.call_task_at_label("es.IDBtnTask", b"ES.TITLE.BTN.CONFIG.ON")
                .unwrap()
            {
                ticks(&mut e, 120);
                opened = true;
            } else {
                ticks(&mut e, 5);
            }
        } else if opened && pick < 55 {
            if e.call_task_at_label("es.IDBtnTask", b"ES.CONFIG.BTN.BACK.ON")
                .unwrap()
            {
                ticks(&mut e, 90);
                opened = false;
            } else {
                ticks(&mut e, 5);
            }
        } else if opened && pick < 85 {
            let (x, y) = tabs[(seed as usize >> 8) % tabs.len()];
            click(&mut e, x, y, 40);
        } else {
            ticks(&mut e, 5 + (seed as usize % 20));
        }
        assert!(
            e.script_errors().is_empty(),
            "seed {SEED:#x} step {step}: {:?}",
            e.script_errors()
        );
        assert!(e.gfx_state().unwrap().logical_layer_count() > 0);
    }
    let (resident_bytes, _evicted) = e.texture_cache_bytes();
    assert!(resident_bytes > 0);
    let _ = saves;
}

fn seeded_navigation_actions(seed: u64, steps: usize) -> Vec<u8> {
    let mut state = seed;
    let mut actions = Vec::with_capacity(steps);
    for _ in 0..steps {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        actions.push((state % 6) as u8);
    }
    actions
}

#[test]
#[ignore = "requires local game data"]
fn fixed_seed_randomized_navigation_and_input_search() {
    const SEED: u64 = 0x0ddc_0ffe_ebad_f00d;
    let (saves, mut e) = boot("random-input-search");
    ticks(&mut e, 540);
    let tabs = [(240, 45), (392, 45), (548, 45), (724, 45)];
    let mut opened = false;
    for (step, action) in seeded_navigation_actions(SEED, 32).into_iter().enumerate() {
        match action {
            0 => {
                if e.call_task_at_label("es.IDBtnTask", b"ES.TITLE.BTN.CONFIG.ON")
                    .unwrap()
                {
                    ticks(&mut e, 120);
                    opened = true;
                } else {
                    ticks(&mut e, 5);
                }
            }
            1 => {
                if opened
                    && e.call_task_at_label("es.IDBtnTask", b"ES.CONFIG.BTN.BACK.ON")
                        .unwrap()
                {
                    ticks(&mut e, 90);
                    opened = false;
                } else {
                    ticks(&mut e, 5);
                }
            }
            2..=3 => {
                if opened {
                    let (x, y) = tabs[(action as usize) % tabs.len()];
                    click(&mut e, x, y, 40);
                } else {
                    click(&mut e, 820, 405, 8);
                }
            }
            4 => {
                e.set_input("KEY_DOWN", true);
                ticks(&mut e, 2);
                e.set_input("KEY_DOWN", false);
                ticks(&mut e, 6);
            }
            _ => {
                click(&mut e, 820, 405, 12);
            }
        }
        assert!(
            e.script_errors().is_empty(),
            "seed {SEED:#x} step {step} action {action}: {:?}",
            e.script_errors()
        );
        assert!(e.gfx_state().unwrap().logical_layer_count() > 0);
    }
    let (resident_bytes, _evicted) = e.texture_cache_bytes();
    assert!(resident_bytes > 0);
    let _ = saves;
}

#[test]
fn minimizer_consumes_fixed_seed_navigation_input_sequence() {
    let actions = seeded_navigation_actions(0x0ddc_0ffe_ebad_f00d, 32);
    let needed = [0u8, 2, 4];
    let fails = |slice: &[u8]| needed.iter().all(|need| slice.contains(need));
    assert!(fails(&actions));
    let minimized = minimize_failing(&actions, &fails);
    assert!(fails(&minimized));
    assert!(minimized.len() <= needed.len());
    assert!(minimized.len() < actions.len());
}

fn minimize_failing<T: Clone>(items: &[T], fails: &dyn Fn(&[T]) -> bool) -> Vec<T> {
    let mut current = items.to_vec();
    if !fails(&current) {
        return current;
    }
    let mut chunk = 2usize;
    while current.len() >= 2 {
        let size = current.len().div_ceil(chunk);
        let mut reduced = false;
        let mut start = 0usize;
        while start < current.len() {
            let end = (start + size).min(current.len());
            let mut candidate = current[..start].to_vec();
            candidate.extend_from_slice(&current[end..]);
            if fails(&candidate) {
                current = candidate;
                chunk = chunk.saturating_sub(1).max(2);
                reduced = true;
                break;
            }
            start = end;
        }
        if !reduced {
            if chunk >= current.len() {
                break;
            }
            chunk = (chunk * 2).min(current.len());
        }
    }
    current
}

#[test]
fn delta_debugging_minimizes_failing_sequence() {
    let items = vec![9u8, 7, 3, 8, 3, 1, 5];
    let fails = |slice: &[u8]| slice.contains(&7) && slice.contains(&1);
    let minimized = minimize_failing(&items, &fails);
    assert_eq!(minimized, vec![7, 1]);
    assert!(!fails(&minimized[..1]));
}

#[test]
#[ignore = "requires local game data"]
fn minus_escape_toggles_the_emergency_screen() {
    use yu_gfx::layer::LayerId;
    use yu_rt::value::{Value, VarRef, VarSpace};
    let esc_mode = VarRef::new(VarSpace::At, 0x0474);
    let (_saves, mut e) = boot("emergency-escape");
    ticks(&mut e, 540);
    assert_eq!(
        e.read_variable(esc_mode, &[115, 17]).unwrap().unwrap(),
        Value::Int(0),
        "the shipped ESC mode is 0 (minimise to the task tray)"
    );
    assert!(yu_host_switch::enable_emergency_escape(&mut e));
    assert_eq!(
        e.read_variable(esc_mode, &[115, 17]).unwrap().unwrap(),
        Value::Int(1),
        "the Switch maps the tray-minimise ESC mode to the dummy screen"
    );
    e.set_cursor(820, 405);
    for _ in 0..53 {
        ticks(&mut e, 2);
        e.set_input("MOUSE_L", true);
        ticks(&mut e, 1);
        e.set_input("MOUSE_L", false);
        ticks(&mut e, 7);
    }
    ticks(&mut e, 60);
    let camouflage = LayerId::new(b":/W0/CAMOUFLAGE");
    let base = LayerId::new(b":/W0/CAMOUFLAGE_BASE");
    let press = |e: &mut Engine| {
        e.set_input("KEY_ESC", true);
        ticks(e, 2);
        e.set_input("KEY_ESC", false);
        ticks(e, 5);
    };
    assert!(e.gfx_state().unwrap().layer(&camouflage).is_none());
    press(&mut e);
    {
        let gfx = e.gfx_state().unwrap();
        assert!(
            gfx.layer(&camouflage).is_some(),
            "ESC opens the camouflage screen"
        );
        assert!(
            gfx.layer(&base).is_some(),
            "the black base layer is created"
        );
    }
    press(&mut e);
    {
        let gfx = e.gfx_state().unwrap();
        assert!(
            gfx.layer(&camouflage).is_none(),
            "a second ESC closes the screen"
        );
        assert!(gfx.layer(&base).is_none());
    }
    assert!(e.script_errors().is_empty(), "{:?}", e.script_errors());
}
