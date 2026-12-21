use std::path::PathBuf;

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

fn main() {
    let mut ctx = GpuContext::new(&yu_render::wgpu::DeviceOptions {
        backends: Some(wgpu::Backends::METAL),
        ..Default::default()
    })
    .unwrap();
    ctx.text_storage = false;
    let data_root = PathBuf::from("dist/macos/Euphoria HD.app/Contents/Resources/game");
    let save_dir = PathBuf::from("/tmp/euph-trace-gray-save");
    let _ = std::fs::remove_dir_all(&save_dir);
    std::fs::create_dir_all(&save_dir).unwrap();
    let mut project = Project::discover(&data_root, None).unwrap();
    project.set_patch_root(Some(PathBuf::from("game")));
    project.clear_update_packs();
    for (rel, z) in embedded_assets_list() {
        project.overlay().insert(rel.replace('/', "\\").as_bytes(), z).unwrap();
    }
    let font_bytes: Vec<std::sync::Arc<Vec<u8>>> = ["MiSans.ttf", "OPPOSans.ttf", "OPPOSerif.ttf"]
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
            personal_path: Some(data_root),
            project_path: None,
        },
        math3d_position_scale: Some(1.28),
        movie_backend: MovieBackend::Builtin,
        patch: PatchSelection::parse("tunnel").unwrap(),
        script_key: Some(SCRIPT_KEY),
        translate: Some(PathBuf::from("game/translate.json")),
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
    let mut e = Engine::new(project, options).unwrap();
    for _ in 0..540 {
        e.tick().unwrap();
    }
    call(&mut e, b"ES.TITLE.BTN.CONFIG.ON", 120);
    for (x, y) in [(240, 52), (392, 52), (548, 52), (724, 52)] {
        click(&mut e, x, y, 150);
    }
    call(&mut e, b"ES.CONFIG.BTN.BACK.ON", 0);
    for f in 0..200u32 {
        e.tick().unwrap();
        let (_, w, h, tex) = e.wgpu_renderer().unwrap().screen_target().unwrap();
        let rgba = readback::dump_texture(&ctx, tex, w, h).unwrap();
        let gray = rgba
            .chunks_exact(4)
            .filter(|p| p[0] == 128 && p[1] == 128 && p[2] == 128)
            .count();
        if gray > 10000 || f < 5 || f % 20 == 0 {
            println!(
                "frame+{f} global_frame={} gray128_px={gray} layers={}",
                e.frame(),
                e.last_report().layers
            );
            if gray > 10000 {
                let mut xs = Vec::new();
                let mut ys = Vec::new();
                for y in 0..h {
                    for x in 0..w {
                        let i = ((y * w + x) * 4) as usize;
                        if rgba[i] == 128 && rgba[i + 1] == 128 && rgba[i + 2] == 128 {
                            xs.push(x);
                            ys.push(y);
                        }
                    }
                }
                println!(
                    "  gray bbox x={}..{} y={}..{}",
                    xs.iter().min().unwrap(),
                    xs.iter().max().unwrap(),
                    ys.iter().min().unwrap(),
                    ys.iter().max().unwrap()
                );
                yu_render::core::png::write_png(
                    format!("/tmp/gray_bug_{f}.png"),
                    &Surface {
                        width: w,
                        height: h,
                        rgba,
                    },
                )
                .unwrap();
                let fref = e.last_frame.as_ref().unwrap();
                if let Some(gfx) = e.gfx_state() {
                    let cids: Vec<u64> = fref
                        .layers
                        .iter()
                        .filter(|l| {
                            let n = l.id.display();
                            n.contains("SPL") && !n.contains("BG")
                        })
                        .filter_map(|l| {
                            if let yu_gfx::TextureRef::Snapshot(id) = l.texture {
                                Some(id.0)
                            } else {
                                None
                            }
                        })
                        .collect();
                    for cid in cids {
                        if let Some(surf) = gfx.frozen_surface(yu_gfx::CopyId(cid)) {
                            match surf {
                                yu_gfx::FrozenSurface::Asset(a) => {
                                    let tex = a.pixels();
                                    let mut a0 = 0usize;
                                    let mut a255 = 0usize;
                                    let mut g128a0 = 0usize;
                                    let mut other_a = 0usize;
                                    for px in tex.rgba.chunks_exact(4) {
                                        if px[3] == 0 {
                                            a0 += 1;
                                            if px[0] == 128 && px[1] == 128 && px[2] == 128 {
                                                g128a0 += 1;
                                            }
                                        } else if px[3] == 255 {
                                            a255 += 1;
                                        } else {
                                            other_a += 1;
                                        }
                                    }
                                    let g128_all = tex
                                        .rgba
                                        .chunks_exact(4)
                                        .filter(|p| p[0] == 128 && p[1] == 128 && p[2] == 128)
                                        .count();
                                    let g128_a255 = tex
                                        .rgba
                                        .chunks_exact(4)
                                        .filter(|p| p[3] == 255 && p[0] == 128 && p[1] == 128 && p[2] == 128)
                                        .count();
                                    let mut a0_colors: std::collections::HashMap<(u8, u8, u8), usize> =
                                        std::collections::HashMap::new();
                                    for px in tex.rgba.chunks_exact(4) {
                                        if px[3] == 0 {
                                            *a0_colors.entry((px[0], px[1], px[2])).or_insert(0) += 1;
                                        }
                                    }
                                    println!(
                                        "  SNAP {cid} canvas={}x{} covered={:?} a0={} a255={} other_a={} g128_a0={} g128_a255={} g128_all={} key={}",
                                        a.canvas().width,
                                        a.canvas().height,
                                        a.region(),
                                        a0,
                                        a255,
                                        other_a,
                                        g128a0,
                                        g128_a255,
                                        g128_all,
                                        String::from_utf8_lossy(&a.key)
                                            .chars()
                                            .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
                                            .collect::<String>()
                                    );
                                }
                                yu_gfx::FrozenSurface::Fill(f) => {
                                    println!("  SNAP {cid} Fill {:?}", f);
                                }
                            }
                        }
                    }
                }
                for l in fref.layers.iter().filter(|l| l.visible && l.alpha > 0) {
                    println!(
                        "  vis {} z={} xy=({:.0},{:.0}) alpha={} aw={} sz={:?} tex={:?} fill={:?}",
                        l.id.display(),
                        l.z,
                        l.transform.x,
                        l.transform.y,
                        l.alpha,
                        l.alpha_aware,
                        l.image_size().map(|s| (s.width, s.height)),
                        l.texture,
                        l.fill
                    );
                }
            }
        }
    }
}

fn call(e: &mut Engine, label: &[u8], n: u32) {
    let t = e
        .task_positions()
        .into_iter()
        .map(|t| t.0)
        .find(|t| t == "es.IDBtnTask" || t == "es.IDSubTask")
        .unwrap_or_default();
    let ok = e.call_task_at_label(&t, label).unwrap_or(false);
    println!("call {} on {} -> {ok}", String::from_utf8_lossy(label), t);
    for _ in 0..n {
        e.tick().unwrap();
    }
}

fn click(e: &mut Engine, x: i64, y: i64, wait: u32) {
    e.set_cursor(x, y);
    for _ in 0..3 {
        e.tick().unwrap();
    }
    e.set_input("MOUSE_L", true);
    e.tick().unwrap();
    e.set_input("MOUSE_L", false);
    for _ in 0..wait {
        e.tick().unwrap();
    }
}

fn embedded_assets_list() -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    fn walk(d: &std::path::Path, root: &std::path::Path, out: &mut Vec<(String, Vec<u8>)>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, root, out);
            } else if p.extension().is_some_and(|x| x == "png") {
                out.push((
                    p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"),
                    std::fs::read(&p).unwrap(),
                ));
            }
        }
    }
    walk(
        std::path::Path::new("localization/assets"),
        std::path::Path::new("localization/assets"),
        &mut out,
    );
    out
}
