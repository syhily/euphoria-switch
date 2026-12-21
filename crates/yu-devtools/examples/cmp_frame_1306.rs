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

fn main() {
    let mut ctx = GpuContext::new(&yu_render::wgpu::DeviceOptions {
        backends: Some(wgpu::Backends::METAL),
        ..Default::default()
    })
    .unwrap();
    ctx.text_storage = false;
    let data_root = PathBuf::from("dist/macos/Euphoria HD.app/Contents/Resources/game");
    let save_dir = PathBuf::from("/tmp/euph-cmp1306-save");
    let _ = std::fs::remove_dir_all(&save_dir);
    std::fs::create_dir_all(&save_dir).unwrap();
    let mut project = Project::discover(&data_root, None).unwrap();
    project.set_patch_root(Some(PathBuf::from("game")));
    project.clear_update_packs();
    for (rel, bytes) in embedded_assets_list() {
        project
            .overlay()
            .insert(rel.replace('/', "\\").as_bytes(), bytes)
            .unwrap();
    }
    project
        .overlay()
        .insert(b"sjis_ext.bin", std::fs::read("game/sjis_ext.bin").unwrap())
        .unwrap();
    let mount_for_soft = project.mount().unwrap();
    let font_bytes: Vec<std::sync::Arc<Vec<u8>>> = ["MiSans.ttf", "OPPOSans.ttf", "OPPOSerif.ttf"]
        .iter()
        .map(|n| std::sync::Arc::new(std::fs::read(format!("localization/fonts/{n}")).unwrap()))
        .collect();
    let tuning = yu_render::core::RenderTuning {
        prefetch: false,
        prefetch_mb: 0,
        asset_cache_mb: 384,
        snapshot_defer: true,
        bilinear_scale: true,
        ..Default::default()
    };
    let options = EngineOptions {
        backend: Backend::Wgpu,
        gpu_backend: yu_render::wgpu::GpuBackend::Auto,
        gpu_context: Some(ctx.clone()),
        font_bytes: font_bytes.clone(),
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
        translate_bytes: Some(std::fs::read("game/translate.json").unwrap()),
        true_names: false,
        tuning,
        ..EngineOptions::default()
    };
    let mut soft_project = Project::discover(&data_root, None).unwrap();
    soft_project.set_patch_root(Some(PathBuf::from("game")));
    soft_project.clear_update_packs();
    for (rel, bytes) in embedded_assets_list() {
        soft_project
            .overlay()
            .insert(rel.replace('/', "\\").as_bytes(), bytes)
            .unwrap();
    }
    let s_store = TextureStore::new_with_tuning(Box::new(soft_project.mount().unwrap()), CODEC, vec![], tuning);
    let mut soft = SoftRenderer::new_with_tuning(s_store, tuning);
    soft.text_composer().set_host_fonts_only(true);
    soft.text_composer().add_font_bytes(&font_bytes);
    soft.text_composer().set_default_font(Some(String::from("MiSans VF")));
    soft.warm_text();
    let _ = mount_for_soft;

    let mut e = Engine::new(project, options).unwrap();
    for _ in 0..540 {
        e.tick().unwrap();
    }
    call(&mut e, b"ES.TITLE.BTN.CONFIG.ON", 120);
    for (x, y) in [(240, 52), (392, 52), (548, 52), (724, 52)] {
        click(&mut e, x, y, 150);
    }
    call(&mut e, b"ES.CONFIG.BTN.BACK.ON", 0);
    for f in 0..60u32 {
        e.tick().unwrap();
        let (_, w, h, tex) = e.wgpu_renderer().unwrap().screen_target().unwrap();
        let rgba = readback::dump_texture(&ctx, tex, w, h).unwrap();
        let gray = rgba
            .chunks_exact(4)
            .filter(|p| p[0] == 128 && p[1] == 128 && p[2] == 128)
            .count();
        if gray > 10000 {
            println!("FOUND f={} global={} gray={gray}", f, e.frame());
            // Also render the last_frame via non-streaming render_frame to get a fresh screen_target
            let frame = e.last_frame.clone().unwrap();
            let out = e.wgpu_renderer_mut().unwrap().render_frame(&frame).unwrap();
            yu_render::core::png::write_png("/tmp/cmp1306_replay_gpu.png", &out.surface).unwrap();
            let mut rep_gray = 0;
            for p in out.surface.rgba.chunks_exact(4) {
                if p[0] == 128 && p[1] == 128 && p[2] == 128 {
                    rep_gray += 1;
                }
            }
            let s_out = soft.render_frame(&frame);
            let mut s_opaque = s_out.surface.rgba.clone();
            for p in s_opaque.chunks_exact_mut(4) {
                p[3] = 255;
            }
            yu_render::core::png::write_png(
                "/tmp/cmp1306_soft.png",
                &Surface {
                    width: s_out.surface.width,
                    height: s_out.surface.height,
                    rgba: s_opaque.clone(),
                },
            )
            .unwrap();
            let mut soft_gray = 0;
            for p in s_opaque.chunks_exact(4) {
                if p[0] == 128 && p[1] == 128 && p[2] == 128 {
                    soft_gray += 1;
                }
            }
            println!("replay GPU gray={rep_gray}, soft gray={soft_gray}");
            for pass in &frame.passes {
                println!(
                    "PASS target={:?} clear={:?} ops={}",
                    pass.target,
                    pass.clear.map(|c| c.rgba),
                    pass.ops.len()
                );
                for (idx, op) in pass.ops.iter().enumerate() {
                    match op {
                        yu_gfx::Op::Layer(l) => {
                            if l.visible && l.alpha > 0 {
                                println!(
                                    "  [{idx}] Layer {} z={} a={} aw={} tex={:?} fill={:?}",
                                    l.id.display(),
                                    l.z,
                                    l.alpha,
                                    l.alpha_aware,
                                    l.texture,
                                    l.fill
                                );
                            }
                        }
                        yu_gfx::Op::Group(g) => {
                            if g.layer.visible {
                                println!(
                                    "  [{idx}] Group {} offscreen={} a={} aw={} blend={:?} xy=({:.0},{:.0})",
                                    g.layer.id.display(),
                                    g.offscreen.display(),
                                    g.layer.alpha,
                                    g.layer.alpha_aware,
                                    g.layer.blend,
                                    g.layer.transform.x,
                                    g.layer.transform.y
                                );
                            }
                        }
                        yu_gfx::Op::Copy(c) => {
                            println!(
                                "  [{idx}] Copy id={} src={:?} dst={} kind={:?}",
                                c.id.0,
                                c.source,
                                c.dest.display(),
                                c.kind
                            );
                        }
                        yu_gfx::Op::Transition(t) => {
                            println!(
                                "  [{idx}] Transition {} z={} vis={} a={} fade={} from={:?} to={:?} blend={:?} aw={}",
                                t.layer.id.display(),
                                t.layer.z,
                                t.layer.visible,
                                t.layer.alpha,
                                t.fade,
                                t.from,
                                t.to,
                                t.layer.blend,
                                t.layer.alpha_aware
                            );
                        }
                        yu_gfx::Op::Mask(m) => {
                            println!("  [{idx}] Mask layer={} vis={}", m.layer.id.display(), m.layer.visible);
                        }
                        yu_gfx::Op::Image(im) => {
                            println!(
                                "  [{idx}] Image src={} dst={:?} action={:?}",
                                im.source.display(),
                                im.target,
                                im.action
                            );
                        }
                    }
                }
            }
            if let Some(gfx) = e.gfx_state() {
                for l in &frame.layers {
                    if l.visible
                        && l.alpha > 0
                        && let Some(surf) = match &l.texture {
                            yu_gfx::TextureRef::Snapshot(id) => gfx.frozen_surface(*id).cloned(),
                            _ => None,
                        }
                        && let yu_gfx::FrozenSurface::Asset(a) = surf
                    {
                        let t = a.pixels();
                        println!(
                            "  SNAP-DETAIL layer={} size={}x{} canvas={}x{} disp={:?} xy=({:.0},{:.0}) a={} aw={} blend={:?} tex={:?}",
                            l.id.display(),
                            t.width,
                            t.height,
                            a.canvas().width,
                            a.canvas().height,
                            l.display_rect.map(|d| d.0),
                            l.transform.x,
                            l.transform.y,
                            l.alpha,
                            l.alpha_aware,
                            l.blend,
                            l.texture
                        );
                        let t = a.pixels();
                        let g = t
                            .rgba
                            .chunks_exact(4)
                            .filter(|p| p[0] == 128 && p[1] == 128 && p[2] == 128)
                            .count();
                        let a0_cnt = t.rgba.chunks_exact(4).filter(|p| p[3] == 0).count();
                        let _a0_rgb = t.rgba.chunks_exact(4).find(|p| p[3] == 0).map(|p| (p[0], p[1], p[2]));
                        let samples: Vec<(u8, u8, u8, u8)> =
                            [(100, 100), (300, 300), (500, 350), (600, 400), (900, 700)]
                                .iter()
                                .map(|&(x, y)| {
                                    let i = ((y * t.width + x) * 4) as usize;
                                    (t.rgba[i], t.rgba[i + 1], t.rgba[i + 2], t.rgba[i + 3])
                                })
                                .collect();
                        println!("    stats: g128={} a0_cnt={} samples={:?}", g, a0_cnt, samples);
                    }
                }
            }
            soft_store_placeholder();
            break;
        }
    }
}
fn soft_store_placeholder() {}
fn call(e: &mut Engine, label: &[u8], n: u32) {
    let t = e
        .task_positions()
        .into_iter()
        .map(|t| t.0)
        .find(|t| t == "es.IDBtnTask" || t == "es.IDSubTask")
        .unwrap_or_default();
    e.call_task_at_label(&t, label).unwrap();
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
