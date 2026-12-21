use std::path::Path;
use std::path::PathBuf;

use yu_engine::SCRIPT_KEY;
use yu_engine::engine::Backend;
use yu_engine::engine::Engine;
use yu_engine::engine::EngineOptions;
use yu_engine::engine::FontChoice;
use yu_engine::patch::PatchSelection;
use yu_engine::project::CODEC;
use yu_engine::project::Project;
use yu_model::event::MovieBackend;
use yu_render::core::Surface;
use yu_render::core::TextureStore;
use yu_render::soft::SoftRenderer;
use yu_render::wgpu::GpuContext;
use yu_render::wgpu::readback;

fn gpu_png(engine: &Engine, ctx: &GpuContext, path: &Path) -> Vec<u8> {
    let (_, w, h, tex) = engine.wgpu_renderer().unwrap().screen_target().unwrap();
    let rgba = readback::dump_texture(ctx, tex, w, h).unwrap();
    for p in rgba.chunks_exact(4) {
        let _ = p;
    }
    let mut opaque = rgba.clone();
    for p in opaque.chunks_exact_mut(4) {
        p[3] = 255;
    }
    yu_render::core::png::write_png(
        path,
        &Surface {
            width: w,
            height: h,
            rgba: opaque,
        },
    )
    .unwrap();
    rgba
}

fn click(e: &mut Engine, x: i64, y: i64, wait: usize) {
    e.set_cursor(x, y);
    for _ in 0..2 {
        e.tick().unwrap();
    }
    e.set_input("MOUSE_L", true);
    e.tick().unwrap();
    e.set_input("MOUSE_L", false);
    for _ in 0..wait {
        e.tick().unwrap();
    }
}

fn main() {
    let out_dir = PathBuf::from("/tmp/euph-diag");
    std::fs::create_dir_all(&out_dir).unwrap();
    let mut ctx = GpuContext::new(&yu_render::wgpu::DeviceOptions {
        backends: Some(wgpu::Backends::METAL),
        ..Default::default()
    })
    .unwrap();
    ctx.text_storage = false;
    let data_root = PathBuf::from("game");
    let save_dir = out_dir.join("save");
    let _ = std::fs::remove_dir_all(&save_dir);
    std::fs::create_dir_all(&save_dir).unwrap();
    let mut project = Project::discover(&data_root, None).unwrap();
    project.set_patch_root(Some(data_root.clone()));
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
    let mut soft_store =
        TextureStore::new_with_tuning(Box::new(project.mount().unwrap()), CODEC, vec![], options.tuning);
    soft_store.set_resident_assets(Default::default());
    let mut soft = SoftRenderer::new_with_tuning(soft_store, options.tuning);
    soft.text_composer().set_host_fonts_only(true);
    soft.text_composer().add_font_bytes(&options.font_bytes);
    soft.text_composer().set_default_font(Some(String::from("MiSans")));
    soft.warm_text();

    let mut engine = Engine::new(project, options).unwrap();
    for _ in 0..540 {
        engine.tick().unwrap();
    }
    gpu_png(&engine, &ctx, &out_dir.join("title.png"));

    for _ in 0..53 {
        engine.set_cursor(820, 405);
        for _ in 0..2 {
            engine.tick().unwrap();
        }
        engine.set_input("MOUSE_L", true);
        engine.tick().unwrap();
        engine.set_input("MOUSE_L", false);
        for _ in 0..7 {
            engine.tick().unwrap();
        }
    }
    for _ in 0..60 {
        engine.tick().unwrap();
    }
    gpu_png(&engine, &ctx, &out_dir.join("prologue.png"));

    engine.debug_jump_task("es.ScenarioScript", 139, 100).unwrap();
    let mut hit_frame = None;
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
            hit_frame = Some(f);
            break;
        }
    }
    println!(
        "hit at {hit_frame:?}, raw text len {:?}",
        engine.debug_text_state().map(|t| t.0.len())
    );
    // advance until full line typed (typewriter finished -> chars visible on layer)
    for _ in 0..180 {
        engine.tick().unwrap();
    }
    let f = engine.last_frame.clone().unwrap();
    println!(
        "text_draws={} text_layout_glyphs={} layers={}",
        f.text_draws.len(),
        f.text_layout.as_ref().map_or(0, |l| l.glyphs.len()),
        f.layers.len()
    );
    for td in f.text_draws.iter().take(10) {
        println!(
            "  text_draw target={} xy=({},{}) bytes={}",
            td.target.display(),
            td.x,
            td.y,
            String::from_utf8_lossy(
                &yu_format::Codec::Cp932
                    .decode_lossy(&td.bytes)
                    .0
                    .into_iter()
                    .collect::<String>()
                    .into_bytes()
            )
            .chars()
            .count()
        );
    }
    for l in f.layers.iter().filter(|l| l.visible) {
        if let Some(sz) = l.image_size()
            && (sz.height > 80 || l.id.display().contains("T"))
        {
            println!(
                "  vis layer {} z={} xy=({:.0},{:.0}) size={}x{} alpha={} a_aware={} tex={:?}",
                l.id.display(),
                l.z,
                l.transform.x,
                l.transform.y,
                sz.width,
                sz.height,
                l.alpha,
                l.alpha_aware,
                std::mem::discriminant(&l.texture)
            );
        }
    }
    let rgba = gpu_png(&engine, &ctx, &out_dir.join("game_full_text_gpu.png"));
    let s_out = soft.render_frame(&f);
    let mut s_rgba = s_out.surface.rgba.clone();
    for p in s_rgba.chunks_exact_mut(4) {
        p[3] = 255;
    }
    yu_render::core::png::write_png(
        out_dir.join("game_full_text_soft.png"),
        &Surface {
            width: s_out.surface.width,
            height: s_out.surface.height,
            rgba: s_rgba.clone(),
        },
    )
    .unwrap();
    let mut diff = 0usize;
    for (a, b) in rgba.chunks_exact(4).zip(s_rgba.chunks_exact(4)) {
        if a[0] != b[0] || a[1] != b[1] || a[2] != b[2] {
            diff += 1;
        }
    }
    println!("game full text gpu vs soft diff px = {diff}");

    // Now open config via menu, and test tab1 click
    let btn_task = "es.IDBtnTask";
    println!(
        "menu call: {}",
        engine.call_task_at_label(btn_task, b"ES.GAMEMAIN.BTN.MENU.ON").unwrap()
    );
    for _ in 0..90 {
        engine.tick().unwrap();
    }
    gpu_png(&engine, &ctx, &out_dir.join("menu.png"));
    println!(
        "config call: {}",
        engine.call_task_at_label(btn_task, b"ES.MENU.BTN.CONFIG.ON").unwrap()
    );
    for _ in 0..120 {
        engine.tick().unwrap();
    }
    gpu_png(&engine, &ctx, &out_dir.join("config_tab0.png"));

    // inspect tab button layers
    {
        let f = engine.last_frame.clone().unwrap();
        for l in f.layers.iter().filter(|l| l.visible) {
            let name = l.id.display();
            if name.contains("TAB") || name.contains("CONFIG") && name.contains("BTN") {
                println!(
                    "  config btn {name} z={} xy=({:.0},{:.0}) sz={:?}",
                    l.z,
                    l.transform.x,
                    l.transform.y,
                    l.image_size().map(|s| (s.width, s.height))
                );
            }
        }
    }

    click(&mut engine, 392, 50, 80);
    gpu_png(&engine, &ctx, &out_dir.join("config_after_click392_50.png"));
    click(&mut engine, 392, 55, 80);
    gpu_png(&engine, &ctx, &out_dir.join("config_after_click392_55.png"));

    // compare each tab with soft
    for tab in 0..4u32 {
        if tab > 0 {
            let tx = [240, 392, 548, 724][tab as usize];
            click(&mut engine, tx, 52, 80);
        }
        let f = engine.last_frame.clone().unwrap();
        let _ = gpu_png(&engine, &ctx, &out_dir.join(format!("config_t{tab}_gpu.png")));
        let s_out = soft.render_frame(&f);
        let mut s_rgba = s_out.surface.rgba.clone();
        for p in s_rgba.chunks_exact_mut(4) {
            p[3] = 255;
        }
        yu_render::core::png::write_png(
            out_dir.join(format!("config_t{tab}_soft.png")),
            &Surface {
                width: s_out.surface.width,
                height: s_out.surface.height,
                rgba: s_rgba,
            },
        )
        .unwrap();
    }

    // save / load screens
    println!(
        "back config: {}",
        engine.call_task_at_label(btn_task, b"ES.CONFIG.BTN.BACK.ON").unwrap()
    );
    for _ in 0..90 {
        engine.tick().unwrap();
    }
    println!(
        "menu again: {}",
        engine.call_task_at_label(btn_task, b"ES.GAMEMAIN.BTN.MENU.ON").unwrap()
    );
    for _ in 0..90 {
        engine.tick().unwrap();
    }
    if engine.call_task_at_label(btn_task, b"ES.MENU.BTN.SAVE.ON").unwrap() {
        for _ in 0..100 {
            engine.tick().unwrap();
        }
        gpu_png(&engine, &ctx, &out_dir.join("save.png"));
        engine.call_task_at_label(btn_task, b"ES.SAVE.BTN.BACK.ON").unwrap();
        for _ in 0..90 {
            engine.tick().unwrap();
        }
    }
    if engine.call_task_at_label(btn_task, b"ES.MENU.BTN.LOAD.ON").unwrap() {
        for _ in 0..100 {
            engine.tick().unwrap();
        }
        gpu_png(&engine, &ctx, &out_dir.join("load.png"));
    }
    println!("script_errors: {:?}", engine.script_errors());
}
