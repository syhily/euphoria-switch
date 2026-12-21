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
    let save_dir = PathBuf::from("/tmp/euph-tip-save");
    let _ = std::fs::remove_dir_all(&save_dir);
    std::fs::create_dir_all(&save_dir).unwrap();
    let mut project = Project::discover(&data_root, None).unwrap();
    project.set_patch_root(Some(data_root.clone()));
    project.clear_update_packs();
    for (rel, z) in embedded_assets_list() {
        project.overlay().insert(rel.replace('/', "\\").as_bytes(), z).unwrap();
    }
    project
        .overlay()
        .insert(b"sjis_ext.bin", std::fs::read("game/sjis_ext.bin").unwrap())
        .unwrap();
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
    // Open CONFIG via title button click directly or label after reaching title
    for f in 0..900u32 {
        e.set_cursor(760, 540);
        e.tick().unwrap();
        if e.call_task_at_label("es.IDBtnTask", b"ES.TITLE.BTN.CONFIG.ON")
            .unwrap_or(false)
        {
            println!("opened config at f={f}");
            break;
        }
    }
    for _ in 0..120 {
        e.tick().unwrap();
    }
    {
        let gfx = e.gfx_state().unwrap();
        let fref = e.last_frame.as_ref().unwrap();
        for l in fref.layers.iter().filter(|l| l.id.display().contains("TIP.ESC.THUMB")) {
            println!(
                "LAYER {} vis={} st={:?} a={} z={} xy=({:.0},{:.0}) size={:?} tex={:?} aw={} clip={:?} blend={:?}",
                l.id.display(),
                l.visible,
                l.status,
                l.alpha,
                l.z,
                l.transform.x,
                l.transform.y,
                l.image_size().map(|s| (s.width, s.height)),
                l.texture,
                l.alpha_aware,
                l.clip,
                l.blend
            );
            if let yu_gfx::TextureRef::Snapshot(id) = l.texture
                && let Some(yu_gfx::FrozenSurface::Asset(a)) = gfx.frozen_surface(id)
            {
                let t = a.pixels();
                let first: Vec<u8> = t.rgba.iter().take(16).copied().collect();
                println!(
                    "   snap id={} size={}x{} region={:?} first_rgba={:?}",
                    id.0,
                    t.width,
                    t.height,
                    a.region(),
                    first
                );
            }
        }
    }
    if let Some(gfx) = e.gfx_state() {
        let target_name = ":/W0/BT.OFFES.CONFIG.TIP.ESC.THUMB=1=1";
        for op in gfx.images().iter().filter(|op| {
            op.target.as_ref().is_some_and(|t| t.display() == target_name) || op.source.display() == target_name
        }) {
            println!(
                "  HIST Image src={} dst={:?} action={:?} alpha_aware={} set={:?} x={:?} y={:?} x2={:?} y2={:?} sx={:?} sy={:?}",
                op.source.display(),
                op.target.as_ref().map(|t| t.display()),
                op.action,
                op.alpha_aware,
                op.set,
                op.x,
                op.y,
                op.x2,
                op.y2,
                op.sx,
                op.sy
            );
        }
        for op in gfx.copies().iter().filter(|op| op.dest.display() == target_name || matches!(&op.source, yu_gfx::CopySource::Layer(l) | yu_gfx::CopySource::Group(l) | yu_gfx::CopySource::Screen(l) if l.display() == target_name)) {
            println!("  HIST Copy {:?} src={:?} dest={}", op.kind, op.source, op.dest.display());
        }
    }
    if let Some(gfx) = e.gfx_state() {
        let target_name = ":/W0/BT.OFFES.CONFIG.TIP.ESC.THUMB=1=1";
        for op in gfx.images().iter().filter(|op| {
            op.target.as_ref().is_some_and(|t| t.display() == target_name) || op.source.display() == target_name
        }) {
            println!(
                "  HIST Image src={} dst={:?} action={:?} alpha_aware={} set={:?} x={:?} y={:?} x2={:?} y2={:?} sx={:?} sy={:?}",
                op.source.display(),
                op.target.as_ref().map(|t| t.display()),
                op.action,
                op.alpha_aware,
                op.set,
                op.x,
                op.y,
                op.x2,
                op.y2,
                op.sx,
                op.sy
            );
        }
        for op in gfx.copies().iter().filter(|op| op.dest.display() == target_name || matches!(&op.source, yu_gfx::CopySource::Layer(l) | yu_gfx::CopySource::Group(l) | yu_gfx::CopySource::Screen(l) if l.display() == target_name)) {
            println!("  HIST Copy {:?} src={:?} dest={}", op.kind, op.source, op.dest.display());
        }
    }
    // Force non-streaming render and read screen
    let frame = e.last_frame.clone().unwrap();
    let out = e.wgpu_renderer_mut().unwrap().render_frame(&frame).unwrap();
    let black = out
        .surface
        .rgba
        .chunks_exact(4)
        .filter(|p| p[0] == 0 && p[1] == 0 && p[2] == 0)
        .count();
    let (_, w, h, tex) = e.wgpu_renderer().unwrap().screen_target().unwrap();
    let scr = readback::dump_texture(&ctx, tex, w, h).unwrap();
    let sblack = scr
        .chunks_exact(4)
        .filter(|p| p[0] == 0 && p[1] == 0 && p[2] == 0)
        .count();
    println!(
        "screen_target black px={sblack}, render_frame black px={black}, CODEC={:?}",
        CODEC
    );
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
