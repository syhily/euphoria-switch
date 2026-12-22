#![allow(clippy::unwrap_used)]

use std::path::Path;

use yu_engine::engine::Backend;
use yu_engine::engine::Engine;
use yu_engine::engine::EngineOptions;
use yu_engine::engine::FontChoice;
use yu_engine::project::Project;
use yu_render::wgpu::DeviceOptions;
use yu_render::wgpu::GpuBackend;
use yu_render::wgpu::GpuContext;

struct StderrLog;
impl log::Log for StderrLog {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Warn
    }
    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            eprintln!("[log {}] {}", record.level(), record.args());
        }
    }
    fn flush(&self) {}
}
static LOGGER: StderrLog = StderrLog;

fn main() {
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(log::LevelFilter::Warn);
    let args: Vec<String> = std::env::args().collect();
    let root = Path::new(args.get(1).map_or("game", String::as_str));
    let frames = args.get(2).map_or(120, |v| v.parse::<u32>().unwrap());
    let shot = Path::new(args.get(3).map_or("target/wgpu-host.png", String::as_str));
    let save = Path::new("target/wgpu-save");

    let context = GpuContext::new(&DeviceOptions {
        backends: Some(wgpu::Backends::METAL),
        ..Default::default()
    })
    .expect("wgpu context");
    println!("adapter={:?}", context.adapter_info);

    let project = Project::discover(root, None).expect("project");
    let localized_scripts = root.join("ysbin").is_dir();
    let translation = root.join("translate.json");
    let patch = yu_engine::patch::PatchSelection::parse(if localized_scripts {
        "gbk"
    } else if translation.is_file() {
        "tunnel"
    } else {
        "original"
    })
    .unwrap();
    let tuning = yu_render::core::RenderTuning {
        prefetch: true,
        prefetch_mb: 192,
        asset_cache_mb: 384,
        snapshot_defer: std::env::var_os("SNAPSHOT_DEFER").is_some(),

        ..yu_render::core::RenderTuning::default()
    };
    let fonts = ["MiSans.ttf", "OPPOSans.ttf", "OPPOSerif.ttf"]
        .iter()
        .map(|name| std::sync::Arc::new(std::fs::read(format!("localization/fonts/{name}")).expect("font")))
        .collect();
    let options = EngineOptions {
        backend: Backend::Wgpu,
        gpu_backend: GpuBackend::Primary,
        gpu_context: Some(context),
        font_bytes: fonts,
        font: FontChoice::HostFont(0),
        font_lock: false,
        warm_text: true,
        save_root: Some(save.to_path_buf()),
        path_overrides: yu_engine::host_paths::HostPathOverrides {
            system_path: Some(root.to_path_buf()),
            appdata_path: Some(save.to_path_buf()),
            personal_path: Some(root.to_path_buf()),
            ..Default::default()
        },
        math3d_position_scale: Some(1.28),
        movie_backend: yu_model::event::MovieBackend::Builtin,
        patch,
        script_key: Some([0x78, 0x1b, 0x73, 0x30]),
        translate: translation.is_file().then_some(translation),
        true_names: false,
        tuning,
        local_time: yu_engine::host_clock::local_now(),
        ..EngineOptions::default()
    };
    let mut engine = Engine::new(project, options).expect("engine");
    for _ in 0..frames {
        engine.tick().expect("tick");
    }
    let bytes = engine.write_png(shot).expect("png");
    let report = engine.last_report();
    let viewport = engine.viewport();
    println!(
        "frame={} viewport={}x{} layers={} active={} visible={} ops={} executed={} skipped={} passes={} drawable={} render_ms={:.1} png={} bytes={}",
        report.frame,
        viewport.width,
        viewport.height,
        report.layers,
        report.active_layers,
        report.visible,
        report.ops,
        report.executed,
        report.skipped,
        report.passes,
        report.drawable,
        report.render_ms,
        shot.display(),
        bytes
    );
    if let Some(render) = engine.render_report() {
        println!(
            "render: ops_total={} drawn={} skipped={} failed_targets={} missing_assets={} text_draws={} text_glyphs={} text_missing={}",
            render.ops_total,
            render.ops_drawn,
            render.skipped_ops_total,
            render.failed_targets.len(),
            render.missing_assets.len(),
            render.text_draws,
            render.text_glyphs,
            render.text_missing
        );
        for skipped in &render.skipped {
            println!(
                "  skipped kind={} reason={} target={} count={}",
                skipped.kind, skipped.reason, skipped.target, skipped.count
            );
        }
        for target in &render.failed_targets {
            println!("  failed target {:?}", String::from_utf8_lossy(target));
        }
        for issue in &render.missing_assets {
            println!("  missing asset {:?}", issue);
        }
        for diag in &render.text_diags {
            println!("  text: {diag}");
        }
    }
    match engine.dump_layers(Path::new("../target/layers"), "") {
        Ok(count) => println!("dumped {count} layers"),
        Err(error) => println!("dump_layers failed: {error}"),
    }
}
