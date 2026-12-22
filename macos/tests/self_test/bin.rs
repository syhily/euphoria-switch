#![allow(clippy::unwrap_used)]

mod visual_audit;

use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;
use std::time::Instant;

use euphoria_macos::app::build_game_engine;
use euphoria_macos::app::install_builtin_cursors;
use euphoria_macos::paths::GAME_TITLE;
use euphoria_macos::paths::HostDirs;
use euphoria_macos::paths::LaunchOptions;
use euphoria_macos::present::MetalPresenter;
use euphoria_macos::window::MacWindow;
use euphoria_macos::window::WINDOW_TITLE;
use yu_engine::engine::Engine;
use yu_render::wgpu::DeviceOptions;
use yu_render::wgpu::GpuContext;

struct Options {
    data_dir: Option<PathBuf>,
    save_dir: Option<PathBuf>,
    frames: u32,
    screenshot: Option<PathBuf>,
    visual_audit: Option<PathBuf>,
}

fn main() {
    let options = match parse_args() {
        Ok(options) => options,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(2);
        }
    };

    if let Err(error) = run(options) {
        eprintln!("macos-self-test: {error}");
        std::process::exit(1);
    }
}

fn parse_args() -> Result<Options, String> {
    let mut options = Options {
        data_dir: None,
        save_dir: None,
        frames: 120,
        screenshot: None,
        visual_audit: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data" => {
                options.data_dir = Some(PathBuf::from(args.next().ok_or("--data requires a directory")?));
            }
            "--save" => {
                options.save_dir = Some(PathBuf::from(args.next().ok_or("--save requires a directory")?));
            }
            "--self-test" => {
                let value = args.next().ok_or("--self-test requires a frame count")?;
                options.frames = value
                    .parse::<u32>()
                    .map_err(|error| format!("invalid --self-test frame count `{value}`: {error}"))?
                    .max(1);
            }
            "--screenshot" => {
                options.screenshot = Some(PathBuf::from(
                    args.next().ok_or("--screenshot requires a PNG file path")?,
                ));
            }
            "--visual-audit" => {
                options.visual_audit = Some(PathBuf::from(
                    args.next().ok_or("--visual-audit requires an output directory")?,
                ));
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    Ok(options)
}

fn run(options: Options) -> Result<(), String> {
    let launch = LaunchOptions {
        data_dir: options.data_dir,
        save_dir: options.save_dir,
        ..LaunchOptions::default()
    };
    let dirs = HostDirs::resolve(&launch)?;
    if !euphoria_macos::paths::is_game_data_dir(&dirs.data_root) {
        return Err(format!(
            "game data not found at {}; pass --data <dir>",
            dirs.data_root.display()
        ));
    }
    fs::create_dir_all(&dirs.save_dir).map_err(|error| format!("create save dir failed: {error}"))?;

    let mut window = MacWindow::create(GAME_TITLE, 1024, 768);
    window.set_title(WINDOW_TITLE);
    let mut ctx = GpuContext::new(&DeviceOptions {
        backends: Some(wgpu::Backends::METAL),
        ..DeviceOptions::default()
    })
    .map_err(|error| format!("Metal adapter/device init failed: {error}"))?;
    ctx.text_storage = false;
    let metallib_dir = euphoria_macos::paths::bundle_resources_dir().map(|res| res.join("metallib"));
    if let Some(dir) = metallib_dir.filter(|path| path.is_dir()) {
        ctx.metallib_dir = Some(dir);
    }
    let mut presenter = MetalPresenter::new(&ctx, window.content_view_ptr(), window.backing_size())?;
    let mut engine = build_game_engine(&dirs, &ctx)?;
    install_builtin_cursors(&mut window);
    yu_host::create::prewarm_engine_assets(&mut engine)?;

    if let Some(out_dir) = options.visual_audit.as_deref() {
        return visual_audit::run_visual_audit(&mut window, &ctx, &mut presenter, &mut engine, out_dir);
    }
    run_self_test(
        &mut window,
        &ctx,
        &mut presenter,
        &mut engine,
        options.frames,
        options.screenshot.as_deref(),
    )
}

fn run_self_test(
    window: &mut MacWindow,
    ctx: &GpuContext,
    presenter: &mut MetalPresenter,
    engine: &mut Engine,
    frames: u32,
    screenshot: Option<&Path>,
) -> Result<(), String> {
    let interval = Duration::from_micros(16_666);
    let mut next_frame = Instant::now();
    let target_path = screenshot.map(Path::to_path_buf);
    let mut last_width = 0u32;
    let mut last_height = 0u32;

    let max_frames = if target_path.is_some() {
        frames.saturating_add(600).max(600)
    } else {
        frames
    };
    for i in 0..max_frames {
        window.pump_once();
        engine
            .tick()
            .map_err(|error| format!("self-test tick {i} failed: {error}"))?;
        if i % 5 == 0 || i + 1 == max_frames {
            let (bw, bh) = window.backing_size();
            presenter.resize(&ctx.device, bw, bh);
            presenter.present(ctx, engine)?;
        }

        if i + 1 >= frames
            && let (Some(path), Some((_, width, height, texture))) = (
                target_path.as_ref(),
                engine.wgpu_renderer().and_then(|r| r.screen_target()),
            )
        {
            let rgba = yu_render::wgpu::readback::dump_texture(ctx, texture, width, height)
                .map_err(|error| format!("read GPU screen target: {error}"))?;
            let non_black = rgba
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|px| px[0] > 8 || px[1] > 8 || px[2] > 8)
                .count();
            last_width = width;
            last_height = height;
            if non_black > 0 {
                let surface = yu_render::core::Surface { width, height, rgba };
                yu_render::core::png::write_png(path, &surface)
                    .map_err(|error| format!("write self-test screenshot {}: {error}", path.display()))?;
                println!(
                    "self-test screen_target: frame={} size={}x{} non_black_px={} layers={} png={}",
                    i + 1,
                    width,
                    height,
                    non_black,
                    engine.last_report().layers,
                    path.display()
                );
                return Ok(());
            }
        }

        next_frame += interval;
        let now = Instant::now();
        if next_frame > now {
            std::thread::sleep((next_frame - now).min(Duration::from_millis(2)));
        } else {
            next_frame = now;
        }
    }

    if let Some(path) = target_path {
        return Err(format!(
            "GPU screen target remained entirely black through frame {max_frames} (last size {last_width}x{last_height}); see {}",
            path.display()
        ));
    }
    println!("self-test ok: frames={frames} (Metal pipeline presented without error)");
    Ok(())
}
