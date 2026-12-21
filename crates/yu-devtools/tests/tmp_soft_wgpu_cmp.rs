use std::path::Path;
use std::path::PathBuf;

use yu_engine::SCRIPT_KEY;
use yu_engine::engine::Backend;
use yu_engine::engine::Engine;
use yu_engine::engine::EngineOptions;
use yu_engine::engine::FontChoice;
use yu_engine::patch::PatchSelection;
use yu_engine::project::Project;
use yu_model::event::MovieBackend;
use yu_render::wgpu::GpuContext;

fn make_engine(root: &Path, overlay_pngs: &Path, save: &Path, backend: Backend, ctx: Option<GpuContext>) -> Engine {
    std::fs::create_dir_all(save).unwrap();
    let project = Project::discover(root, None).unwrap();
    for (rel, bytes) in walk_overlay(overlay_pngs) {
        project.overlay().insert(rel.as_bytes(), bytes).unwrap();
    }
    project
        .overlay()
        .insert(b"sjis_ext.bin", std::fs::read("localization/sjis_ext.bin").unwrap())
        .unwrap();
    let font_bytes = ["MiSans.ttf", "OPPOSans.ttf", "OPPOSerif.ttf"]
        .iter()
        .map(|n| std::sync::Arc::new(std::fs::read(format!("localization/fonts/{n}")).unwrap()))
        .collect();
    let mut tuning = yu_render::core::RenderTuning {
        prefetch: false,
        prefetch_mb: 0,
        asset_cache_mb: 384,
        snapshot_defer: true,
        bilinear_scale: true,
        ..Default::default()
    };
    tuning.font_fallback = true;
    let options = EngineOptions {
        backend,
        gpu_backend: yu_render::wgpu::GpuBackend::Auto,
        gpu_context: ctx,
        font_bytes,
        font: FontChoice::HostFont(0),
        font_lock: false,
        host_fonts_only: true,
        warm_text: true,
        save_root: Some(save.to_path_buf()),
        path_overrides: yu_engine::host_paths::HostPathOverrides {
            system_path: Some(root.to_path_buf()),
            appdata_path: Some(save.to_path_buf()),
            personal_path: Some(root.to_path_buf()),
            project_path: None,
        },
        math3d_position_scale: Some(1.28),
        movie_backend: MovieBackend::Builtin,
        patch: PatchSelection::parse("tunnel").unwrap(),
        script_key: Some(SCRIPT_KEY),
        translate_bytes: Some(std::fs::read(root.join("translate.json")).unwrap()),
        local_time: yu_model::clock::HostLocalTime::new(2026, 11, 12, 12, 34, 20, 0),
        tuning,
        ..EngineOptions::default()
    };
    Engine::new(project, options).unwrap()
}

fn walk_overlay(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "png") {
                let rel = p.strip_prefix(dir).unwrap().to_string_lossy().replace('/', "\\");
                out.push((rel, std::fs::read(&p).unwrap()));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

struct Stat {
    tag: String,
    frame: u32,
    diff_px: usize,
    max_delta: u8,
    bbox: (usize, usize, usize, usize),
}

fn cmp(tag: &str, w: &Engine, s: &Engine, stats: &mut Vec<Stat>) {
    let ws = w.last_surface.as_ref().unwrap();
    let ss = s.last_surface.as_ref().unwrap();
    let (sw, sh) = (ws.width as usize, ws.height as usize);
    let mut diff = 0usize;
    let mut max_d = 0u8;
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
    for y in 0..sh {
        for x in 0..sw {
            let i = (y * sw + x) * 4;
            let a = &ws.rgba[i..i + 4];
            let b = &ss.rgba[i..i + 4];
            if a[..3] != b[..3] {
                diff += 1;
                for c in 0..3 {
                    max_d = max_d.max(a[c].abs_diff(b[c]));
                }
                if x < x0 {
                    x0 = x;
                }
                if x > x1 {
                    x1 = x;
                }
                if y < y0 {
                    y0 = y;
                }
                if y > y1 {
                    y1 = y;
                }
            }
        }
    }
    stats.push(Stat {
        tag: tag.to_string(),
        frame: w.frame() as u32,
        diff_px: diff,
        max_delta: max_d,
        bbox: (x0, y0, x1, y1),
    });
}

fn step_pair(w: &mut Engine, s: &mut Engine, n: u32, tag: &str, stats: &mut Vec<Stat>) {
    for _ in 0..n {
        w.tick().unwrap();
        s.tick().unwrap();
        cmp(tag, w, s, stats);
    }
}

fn click_pair(w: &mut Engine, s: &mut Engine, x: i64, y: i64, wait: u32, stats: &mut Vec<Stat>) {
    w.set_cursor(x, y);
    s.set_cursor(x, y);
    step_pair(w, s, 3, "click-hover", stats);
    w.set_input("MOUSE_L", true);
    s.set_input("MOUSE_L", true);
    step_pair(w, s, 1, "click-down", stats);
    w.set_input("MOUSE_L", false);
    s.set_input("MOUSE_L", false);
    step_pair(w, s, wait, "click-wait", stats);
}

fn call_pair(w: &mut Engine, s: &mut Engine, label: &[u8], wait: u32, stats: &mut Vec<Stat>) {
    let rw = w.call_task_at_label("es.IDBtnTask", label).unwrap_or(false);
    let rs = s.call_task_at_label("es.IDBtnTask", label).unwrap_or(false);
    if !rw || !rs {
        eprintln!("call {:?} rw={rw} rs={rs}", String::from_utf8_lossy(label));
    }
    step_pair(w, s, wait, &format!("call:{}", String::from_utf8_lossy(label)), stats);
}

#[test]
#[ignore]
fn tmp_soft_vs_wgpu_parity() {
    let root_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let cwd_backup = std::env::current_dir().unwrap();
    std::env::set_current_dir(&root_dir).unwrap();
    let data = root_dir.join("game");
    let mut ctx = GpuContext::new(&yu_render::wgpu::DeviceOptions {
        backends: Some(wgpu::Backends::METAL),
        ..Default::default()
    })
    .unwrap();
    ctx.text_storage = false;
    let base = PathBuf::from("/tmp/euph-cmp-rel");
    let _ = std::fs::remove_dir_all(&base);
    let mut we = make_engine(
        &data,
        root_dir.join("localization/assets").as_path(),
        &base.join("w"),
        Backend::Wgpu,
        Some(ctx),
    );
    let mut se = make_engine(
        &data,
        root_dir.join("localization/assets").as_path(),
        &base.join("s"),
        Backend::Soft,
        None,
    );
    let mut stats = Vec::new();

    step_pair(&mut we, &mut se, 540, "boot-title", &mut stats);
    for (i, (x, y)) in [(240, 52), (392, 52), (548, 52), (724, 52)].iter().enumerate() {
        let ok_w = we
            .call_task_at_label("es.IDBtnTask", b"ES.TITLE.BTN.CONFIG.ON")
            .unwrap_or(false);
        let ok_s = se
            .call_task_at_label("es.IDBtnTask", b"ES.TITLE.BTN.CONFIG.ON")
            .unwrap_or(false);
        eprintln!("title config open w={ok_w} s={ok_s}");
        step_pair(&mut we, &mut se, 120, "title-config-open", &mut stats);
        click_pair(&mut we, &mut se, *x, *y, 120, &mut stats);
        let ws = we.last_surface.as_ref().unwrap();
        let ss = se.last_surface.as_ref().unwrap();
        yu_render::core::png::write_png(format!("/tmp/euph-cmp-rel/tcfg{i}_w.png"), ws).unwrap();
        yu_render::core::png::write_png(format!("/tmp/euph-cmp-rel/tcfg{i}_s.png"), ss).unwrap();
        call_pair(&mut we, &mut se, b"ES.CONFIG.BTN.BACK.ON", 90, &mut stats);
    }

    for _ in 0..53 {
        click_pair(&mut we, &mut se, 820, 405, 7, &mut stats);
    }
    step_pair(&mut we, &mut se, 60, "prologue", &mut stats);

    we.debug_jump_task("es.ScenarioScript", 139, 100).unwrap();
    se.debug_jump_task("es.ScenarioScript", 139, 100).unwrap();
    for _ in 0..400u32 {
        we.set_cursor(820, 405);
        se.set_cursor(820, 405);
        we.set_input("MOUSE_L", true);
        se.set_input("MOUSE_L", true);
        step_pair(&mut we, &mut se, 1, "s139-click", &mut stats);
        we.set_input("MOUSE_L", false);
        se.set_input("MOUSE_L", false);
        step_pair(&mut we, &mut se, 5, "s139-wait", &mut stats);
        let (raw_text, _) = we.debug_text_state().unwrap_or_default();
        let text: String = yu_format::Codec::Cp932.decode_lossy(&raw_text).0.into_iter().collect();
        if text.contains("梨香也不太明白") {
            break;
        }
    }
    step_pair(&mut we, &mut se, 200, "line-typewriter", &mut stats);
    yu_render::core::png::write_png("/tmp/euph-cmp-rel/s139_w.png", we.last_surface.as_ref().unwrap()).unwrap();
    yu_render::core::png::write_png("/tmp/euph-cmp-rel/s139_s.png", se.last_surface.as_ref().unwrap()).unwrap();

    call_pair(&mut we, &mut se, b"ES.GAMEMAIN.BTN.MENU.ON", 90, &mut stats);
    call_pair(&mut we, &mut se, b"ES.MENU.BTN.CONFIG.ON", 120, &mut stats);
    for (x, y) in [(392, 52), (548, 52), (724, 52), (240, 52)] {
        click_pair(&mut we, &mut se, x, y, 120, &mut stats);
    }
    call_pair(&mut we, &mut se, b"ES.CONFIG.BTN.BACK.ON", 90, &mut stats);
    call_pair(&mut we, &mut se, b"ES.MENU.BTN.SAVE.ON", 120, &mut stats);
    call_pair(&mut we, &mut se, b"ES.SAVE.BTN.BACK.ON", 90, &mut stats);
    call_pair(&mut we, &mut se, b"ES.MENU.BTN.LOAD.ON", 120, &mut stats);
    call_pair(&mut we, &mut se, b"ES.LOAD.BTN.BACK.ON", 90, &mut stats);
    call_pair(&mut we, &mut se, b"ES.MENU.BTN.BACK.ON", 90, &mut stats);

    let mut by_tag: std::collections::BTreeMap<String, Vec<&Stat>> = std::collections::BTreeMap::new();
    for st in &stats {
        by_tag.entry(st.tag.clone()).or_default().push(st);
    }
    for (tag, items) in &by_tag {
        let mean = items.iter().map(|s| s.diff_px).sum::<usize>() as f64 / items.len() as f64;
        let worst = items.iter().max_by_key(|s| s.diff_px).unwrap();
        println!(
            "SUMMARY {tag:28} n={:4} mean_diff={mean:8.1} worst={} max_delta={} bbox={:?} at f={}",
            items.len(),
            worst.diff_px,
            worst.max_delta,
            worst.bbox,
            worst.frame
        );
    }
    println!(
        "TOTAL frames={} script_errors_w={:?} script_errors_s={:?}",
        stats.len(),
        we.script_errors(),
        se.script_errors()
    );
    let _ = cwd_backup;
}
