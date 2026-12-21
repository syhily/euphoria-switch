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

fn make_engine(root: &Path, patch_root: &Path, save: &Path, backend: Backend, ctx: Option<GpuContext>) -> Engine {
    std::fs::create_dir_all(save).unwrap();
    let mut project = Project::discover(root, None).unwrap();
    project.set_patch_root(Some(patch_root.to_path_buf()));
    let font_bytes = ["MiSans.ttf", "OPPOSans.ttf", "OPPOSerif.ttf"]
        .iter()
        .map(|n| std::sync::Arc::new(std::fs::read(format!("localization/fonts/{n}")).unwrap()))
        .collect();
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
            system_path: Some(patch_root.to_path_buf()),
            appdata_path: Some(save.to_path_buf()),
            personal_path: Some(patch_root.to_path_buf()),
            project_path: None,
        },
        math3d_position_scale: Some(1.28),
        movie_backend: MovieBackend::Builtin,
        patch: PatchSelection::parse("tunnel").unwrap(),
        script_key: Some(SCRIPT_KEY),
        translate: Some(patch_root.join("translate.json")),
        true_names: false,
        tuning: yu_render::core::RenderTuning {
            prefetch: true,
            prefetch_mb: 192,
            asset_cache_mb: 384,
            snapshot_defer: true,
            bilinear_scale: true,
            ..Default::default()
        },
        ..EngineOptions::default()
    };
    Engine::new(project, options).unwrap()
}

fn cmp(tag: &str, f: u32, w: &Engine, s: &Engine, worst: &mut usize, sum_diff: &mut u64, frames: &mut u32) {
    let ws = w.last_surface.as_ref().unwrap();
    let ss = s.last_surface.as_ref().unwrap();
    let mut diff = 0usize;
    let mut max_d = 0u8;
    for (a, b) in ws.rgba.chunks_exact(4).zip(ss.rgba.chunks_exact(4)) {
        if a[..3] != b[..3] {
            diff += 1;
            for c in 0..3 {
                max_d = max_d.max(a[c].abs_diff(b[c]));
            }
        }
    }
    if f % 10 == 0 || diff == 0 && f < 5 {
        println!("{tag} f={f:4} diff_px={diff:7} max_ch_delta={max_d}");
    }
    if diff > *worst {
        *worst = diff;
    }
    *sum_diff += diff as u64;
    *frames += 1;
}

#[allow(clippy::too_many_arguments)]
fn step_pair(
    w: &mut Engine,
    s: &mut Engine,
    n: u32,
    tag: &str,
    worst: &mut usize,
    sum_diff: &mut u64,
    frames: &mut u32,
) {
    for f in 0..n {
        w.tick().unwrap();
        s.tick().unwrap();
        cmp(tag, f, w, s, worst, sum_diff, frames);
    }
}

#[allow(clippy::too_many_arguments)]
fn click_pair(
    w: &mut Engine,
    s: &mut Engine,
    x: i64,
    y: i64,
    wait: u32,
    worst: &mut usize,
    sum_diff: &mut u64,
    frames: &mut u32,
) {
    w.set_cursor(x, y);
    s.set_cursor(x, y);
    step_pair(w, s, 2, "hover", worst, sum_diff, frames);
    w.set_input("MOUSE_L", true);
    s.set_input("MOUSE_L", true);
    step_pair(w, s, 1, "down", worst, sum_diff, frames);
    w.set_input("MOUSE_L", false);
    s.set_input("MOUSE_L", false);
    step_pair(w, s, wait, "wait", worst, sum_diff, frames);
}

fn main() {
    let root = PathBuf::from("dist/macos/Euphoria HD.app/Contents/Resources/game");
    let game = PathBuf::from("game");
    let mut ctx = GpuContext::new(&yu_render::wgpu::DeviceOptions {
        backends: Some(wgpu::Backends::METAL),
        ..Default::default()
    })
    .unwrap();
    ctx.text_storage = false;
    let base = PathBuf::from("/tmp/euph-cmp");
    let _ = std::fs::remove_dir_all(&base);
    let mut w = make_engine(&root, &game, &base.join("wsave"), Backend::Wgpu, Some(ctx));
    let mut s = make_engine(&root, &game, &base.join("ssave"), Backend::Soft, None);
    let mut worst = 0usize;
    let mut sum_diff = 0u64;
    let mut frames = 0u32;

    step_pair(&mut w, &mut s, 540, "title", &mut worst, &mut sum_diff, &mut frames);
    click_pair(&mut w, &mut s, 392, 52, 120, &mut worst, &mut sum_diff, &mut frames);
    click_pair(&mut w, &mut s, 240, 52, 90, &mut worst, &mut sum_diff, &mut frames);
    click_pair(&mut w, &mut s, 548, 52, 90, &mut worst, &mut sum_diff, &mut frames);
    click_pair(&mut w, &mut s, 724, 52, 90, &mut worst, &mut sum_diff, &mut frames);
    println!(
        "after title config: worst_diff={worst} mean_diff={:.1} frames={frames}",
        sum_diff as f64 / frames as f64
    );

    // close config, start game
    w.call_task_at_label("es.IDBtnTask", b"ES.CONFIG.BTN.BACK.ON").unwrap();
    s.call_task_at_label("es.IDBtnTask", b"ES.CONFIG.BTN.BACK.ON").unwrap();
    step_pair(&mut w, &mut s, 90, "back-title", &mut worst, &mut sum_diff, &mut frames);

    for _ in 0..53 {
        click_pair(&mut w, &mut s, 820, 405, 7, &mut worst, &mut sum_diff, &mut frames);
    }
    step_pair(&mut w, &mut s, 60, "story", &mut worst, &mut sum_diff, &mut frames);

    w.debug_jump_task("es.ScenarioScript", 139, 100).unwrap();
    s.debug_jump_task("es.ScenarioScript", 139, 100).unwrap();
    for f in 0..400u32 {
        if f % 6 == 0 {
            w.set_cursor(820, 405);
            s.set_cursor(820, 405);
            w.set_input("MOUSE_L", true);
            s.set_input("MOUSE_L", true);
        } else if f % 6 == 1 {
            w.set_input("MOUSE_L", false);
            s.set_input("MOUSE_L", false);
        }
        w.tick().unwrap();
        s.tick().unwrap();
        cmp("s139", f, &w, &s, &mut worst, &mut sum_diff, &mut frames);
        let (raw_text, _) = w.debug_text_state().unwrap_or_default();
        let text: String = yu_format::Codec::Cp932.decode_lossy(&raw_text).0.into_iter().collect();
        if text.contains("梨香也不太明白") {
            break;
        }
    }
    step_pair(&mut w, &mut s, 180, "line-full", &mut worst, &mut sum_diff, &mut frames);
    println!(
        "after story: worst_diff={worst} mean_diff={:.1} frames={frames}",
        sum_diff as f64 / frames as f64
    );

    w.call_task_at_label("es.IDBtnTask", b"ES.GAMEMAIN.BTN.MENU.ON")
        .unwrap();
    s.call_task_at_label("es.IDBtnTask", b"ES.GAMEMAIN.BTN.MENU.ON")
        .unwrap();
    step_pair(&mut w, &mut s, 90, "menu", &mut worst, &mut sum_diff, &mut frames);
    w.call_task_at_label("es.IDBtnTask", b"ES.MENU.BTN.CONFIG.ON").unwrap();
    s.call_task_at_label("es.IDBtnTask", b"ES.MENU.BTN.CONFIG.ON").unwrap();
    step_pair(&mut w, &mut s, 120, "config", &mut worst, &mut sum_diff, &mut frames);
    for (x, y) in [(392, 52), (548, 52), (724, 52), (240, 52)] {
        click_pair(&mut w, &mut s, x, y, 120, &mut worst, &mut sum_diff, &mut frames);
    }
    println!(
        "final: worst_diff={worst} mean_diff={:.1} frames={frames} script_errors_w={:?} script_errors_s={:?}",
        sum_diff as f64 / frames as f64,
        w.script_errors(),
        s.script_errors()
    );
}
