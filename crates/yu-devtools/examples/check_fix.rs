use std::path::Path;

use yu_engine::SCRIPT_KEY;
use yu_engine::engine::Backend;
use yu_engine::engine::Engine;
use yu_engine::engine::EngineOptions;
use yu_engine::engine::FontChoice;
use yu_engine::patch::PatchSelection;
use yu_engine::project::Project;
use yu_model::event::MovieBackend;
use yu_render::core::Surface;
use yu_render::wgpu::GpuContext;
use yu_render::wgpu::readback;

fn gpu_png(engine: &Engine, ctx: &GpuContext, path: impl AsRef<Path>) -> Vec<u8> {
    let (_, w, h, tex) = engine.wgpu_renderer().unwrap().screen_target().unwrap();
    let rgba = readback::dump_texture(ctx, tex, w, h).unwrap();
    yu_render::core::png::write_png(
        path.as_ref(),
        &Surface {
            width: w,
            height: h,
            rgba: rgba.clone(),
        },
    )
    .unwrap();
    rgba
}

fn main() {
    let out_dir = Path::new("/tmp/euph-dbg");
    let mut ctx = GpuContext::new(&yu_render::wgpu::DeviceOptions {
        backends: Some(wgpu::Backends::METAL),
        ..Default::default()
    })
    .unwrap();
    ctx.text_storage = false;
    let data_root = Path::new("dist/macos/Euphoria HD.app/Contents/Resources/game").to_path_buf();
    let save_dir = out_dir.join("save_fixcheck4");
    let _ = std::fs::remove_dir_all(&save_dir);
    std::fs::create_dir_all(&save_dir).unwrap();
    let mut project0 = Project::discover(&data_root, None).unwrap();
    project0.set_patch_root(Some(data_root.clone()));
    let font_bytes = ["MiSans.ttf", "OPPOSans.ttf", "OPPOSerif.ttf"]
        .iter()
        .map(|n| std::sync::Arc::new(std::fs::read(format!("localization/fonts/{n}")).unwrap()))
        .collect();
    let options = EngineOptions {
        backend: Backend::Wgpu,
        gpu_backend: yu_render::wgpu::GpuBackend::Auto,
        gpu_context: Some(ctx.clone()),
        font_bytes,
        font: FontChoice::HostFont(0),
        font_lock: false,
        host_fonts_only: true,
        warm_text: true,
        save_root: Some(save_dir.clone()),
        path_overrides: yu_engine::host_paths::HostPathOverrides {
            system_path: Some(data_root.clone()),
            appdata_path: Some(save_dir),
            personal_path: Some(data_root.clone()),
            project_path: None,
        },
        math3d_position_scale: Some(1.28),
        movie_backend: MovieBackend::Builtin,
        patch: PatchSelection::parse("tunnel").unwrap(),
        script_key: Some(SCRIPT_KEY),
        translate: Some(data_root.join("translate.json")),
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
    let mut engine = Engine::new(project0, options).unwrap();
    for _ in 0..540 {
        engine.tick().unwrap();
    }
    for f in 0..520 {
        if f % 10 == 0 {
            engine.set_cursor(820, 405);
            engine.set_input("MOUSE_L", true);
        } else if f % 10 == 1 {
            engine.set_input("MOUSE_L", false);
        }
        engine.tick().unwrap();
    }
    for _ in 0..60 {
        engine.tick().unwrap();
    }
    engine.debug_jump_task("es.ScenarioScript", 139, 100).unwrap();

    for f in 0..400u32 {
        if f % 6 == 0 {
            engine.set_cursor(820, 405);
            engine.set_input("MOUSE_L", true);
        } else if f % 6 == 1 {
            engine.set_input("MOUSE_L", false);
        }
        engine.tick().unwrap();
        let (raw_text, _) = engine.debug_text_state().unwrap_or_default();
        let text: String = yu_format::Codec::Cp932.decode_lossy(&raw_text).0.into_iter().collect();
        if text.contains("梨香也不太明白") {
            gpu_png(&engine, &ctx, out_dir.join("clean_target.png"));
            break;
        }
    }

    let btn_task = if engine.task_positions().iter().any(|(t, _, _)| t == "es.IDBtnTask") {
        "es.IDBtnTask"
    } else {
        "es.IDSubTask"
    };
    engine.call_task_at_label(btn_task, b"ES.GAMEMAIN.BTN.MENU.ON").unwrap();
    for _ in 0..60 {
        engine.tick().unwrap();
    }
    engine.call_task_at_label(btn_task, b"ES.MENU.BTN.CONFIG.ON").unwrap();
    for _ in 0..120 {
        engine.tick().unwrap();
    }
    for tab in 0..4u32 {
        if tab > 0 {
            let tx = [240, 392, 548, 724][tab as usize];
            engine.set_cursor(tx, 45);
            engine.set_input("MOUSE_L", true);
            engine.tick().unwrap();
            engine.set_input("MOUSE_L", false);
        }
        for _ in 0..60 {
            engine.tick().unwrap();
        }
        let rgba = gpu_png(&engine, &ctx, out_dir.join(format!("clean_tab{tab}.png")));
        println!(
            "clean tab{tab} screen_target non255_alpha={}",
            rgba.chunks_exact(4).filter(|p| p[3] != 255).count()
        );

        let screen_now = gpu_png(&engine, &ctx, out_dir.join(format!("first_render_tab{tab}.png")));
        let frame = engine.last_frame.clone().unwrap();
        let out1 = engine.wgpu_renderer_mut().unwrap().render_frame(&frame).unwrap();
        yu_render::core::png::write_png(out_dir.join(format!("second_render_tab{tab}.png")), &out1.surface).unwrap();
        let i1 = (572 * out1.surface.width as usize + 420) * 4;
        let diff1_screen = out1
            .surface
            .rgba
            .chunks_exact(4)
            .zip(screen_now.chunks_exact(4))
            .filter(|(a, b)| a[..3] != b[..3])
            .count();
        println!(
            "  DIFF first_tick_screen_target vs replay1 rgb_diff_px={diff1_screen}, replay1 px(420,572)={:?} replay2_screen_now px(420,572)={:?}",
            &out1.surface.rgba[i1..i1 + 4],
            &gpu_png(&engine, &ctx, out_dir.join(format!("after_replay_screen_tab{tab}.png")))[i1..i1 + 4]
        );
        let out = engine.wgpu_renderer_mut().unwrap().render_frame(&frame).unwrap();
        yu_render::core::png::write_png(out_dir.join(format!("ret_render_tab{tab}.png")), &out.surface).unwrap();
        let i = (572 * out.surface.width as usize + 420) * 4;
        println!(
            "  RET tab{tab} px(420,572)={:?} rgba_alpha_non255={}",
            &out.surface.rgba[i..i + 4],
            out.surface.rgba.chunks_exact(4).filter(|p| p[3] != 255).count()
        );
    }
}
