#![allow(clippy::unwrap_used)]

use std::path::Path;

use yu_engine::engine::Engine;
use yu_engine::engine::EngineOptions;
use yu_engine::engine::FontChoice;
use yu_engine::project::Project;
use yu_render::wgpu::DeviceOptions;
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
    let tuning = yu_render::core::RenderTuning {
        prefetch: true,
        prefetch_mb: 192,
        asset_cache_mb: 384,

        ..yu_render::core::RenderTuning::default()
    };
    let fonts = ["MiSans.ttf", "OPPOSans.ttf", "OPPOSerif.ttf"]
        .iter()
        .map(|name| std::sync::Arc::new(std::fs::read(format!("localization/fonts/{name}")).expect("font")))
        .collect();
    let options = EngineOptions {
        gpu_context: Some(context),
        font_bytes: fonts,
        font: FontChoice::HostFont(0),
        warm_text: true,
        save_root: Some(save.to_path_buf()),
        path_overrides: yu_engine::host_paths::HostPathOverrides {
            system_path: Some(root.to_path_buf()),
            appdata_path: Some(save.to_path_buf()),
            personal_path: Some(root.to_path_buf()),
            ..Default::default()
        },
        tuning,
        local_time: yu_engine::local_now(),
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
            "render: ops_total={} drawn={} skipped={} missing_assets={} text_draws={} text_glyphs={} text_missing={}",
            render.ops_total,
            render.ops_drawn,
            render.skipped_ops_total,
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
        for issue in &render.missing_assets {
            println!("  missing asset {:?}", issue);
        }
        for diag in &render.text_diags {
            println!("  text: {diag}");
        }
    }
    if let Some(surface) = engine.wgpu_renderer().map(|renderer| renderer.render_phases().surface) {
        println!(
            "surface: apply_us={} versions={} cow_bytes={} flushes={} encoder_submits={} readpoint_submits={} executed={} readback_bytes={} readback_us={} p50={} p95={} p99={} retired={} resident_bytes={} cpu_pixels_bytes={} input_bytes={}",
            surface.command_apply_us,
            surface.versions_created,
            surface.cow_bytes,
            surface.flush_count,
            surface.encoder_submits,
            surface.readpoint_submits,
            surface.executed,
            surface.readback_bytes,
            surface.readback_us,
            surface.readback_p50_us,
            surface.readback_p95_us,
            surface.readback_p99_us,
            surface.retired_after_fence,
            surface.resident_bytes,
            surface.cpu_pixels_bytes,
            surface.input_bytes
        );
    }
    if let Some(state) = engine.gfx_state() {
        let table = state.surfaces.surface_table();
        println!("surface table: {} slots", table.len());
        for entry in &table {
            match entry.version.as_ref() {
                Some(version) => println!(
                    "  layer={} epoch={} authority={:?} version={} seq={} kind={} canvas={}x{} display={}x{} base={:?} sources={:?} snapshot={:?}",
                    String::from_utf8_lossy(entry.layer.as_bytes()),
                    entry.epoch,
                    entry.authority,
                    version.id.as_u64(),
                    version.seq,
                    version.kind.name(),
                    version.canvas().width,
                    version.canvas().height,
                    version.size().width,
                    version.size().height,
                    version.kind,
                    version.sources,
                    version.snapshot
                ),
                None => println!(
                    "  layer={} epoch={} authority={:?} version=none",
                    String::from_utf8_lossy(entry.layer.as_bytes()),
                    entry.epoch,
                    entry.authority
                ),
            }
        }
        let stats = state.surfaces.surface_stats();
        println!(
            "surface totals: commands={} versions={} resident_layers={} installed_bytes={} pinned_bytes={}",
            stats.commands, stats.versions_created, stats.resident_layers, stats.installed_bytes, stats.pinned_bytes
        );
    }
    match engine.dump_layers(Path::new("../target/layers"), "") {
        Ok(count) => println!("dumped {count} layers"),
        Err(error) => println!("dump_layers failed: {error}"),
    }
}
