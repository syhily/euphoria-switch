mod present;
mod self_test;
mod sync;

use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use flate2::read::ZlibDecoder;
use yu_engine::SCRIPT_KEY;
use yu_engine::engine::Backend;
use yu_engine::engine::Engine;
use yu_engine::engine::EngineOptions;
use yu_engine::engine::FontChoice;
use yu_engine::patch::PatchSelection;
use yu_engine::project::Project;
use yu_render::wgpu::GpuContext;

use crate::audio::WinAudio;
pub(crate) use crate::dx12_init::create_cpu_composition_with_d3d12_present;
pub(crate) use crate::dx12_init::create_dx12_gpu_context;
pub(crate) use crate::dx12_init::dxc_path as bundled_dxc_path;
use crate::input;
use crate::paths::HostDirs;
use crate::paths::LaunchOptions;
use crate::present::DxPresenter;
use crate::window::RawInputEvent;
use crate::window::WinWindow;

include!(concat!(env!("OUT_DIR"), "/embedded_assets.rs"));

use self::present::HostPresenter;
use self::present::TimerResolutionGuard;
use self::present::sleep_until_next_tick;
use self::self_test::decode_png_rgba;
use self::self_test::run_self_test;
use self::self_test::warp_game_cursor_to_client;
use self::self_test::write_boot;
use self::sync::WindowSync;
use self::sync::handle_engine_dialogs;
use self::sync::handle_tray_events;
use self::sync::sync_window_with_engine;

pub const WINDOW_TITLE: &str = "Euphoria HD";

const DEFAULT_FONT_FAMILY_FALLBACK: &str = yu_engine::engine::DEFAULT_HOST_FONT_FAMILY;

#[derive(Debug, Clone, Default)]
pub struct RunOptions {
    pub launch: LaunchOptions,
    pub self_test_frames: Option<u32>,
    pub screenshot: Option<PathBuf>,
    pub no_audio: bool,
}

pub(crate) fn decompress_z(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut dec = ZlibDecoder::new(bytes);
    let mut out = Vec::new();
    dec.read_to_end(&mut out)
        .map_err(|e| format!("zlib decompress failed: {e}"))?;
    Ok(out)
}

pub fn font_bytes_list() -> Vec<Arc<Vec<u8>>> {
    [MISANS_Z, OPPOSANS_Z, OPPOSERIF_Z]
        .iter()
        .filter_map(|z| decompress_z(z).ok())
        .map(Arc::new)
        .collect()
}

fn install_embedded_overlays(project: &mut Project) -> Result<(), String> {
    let embedded = crate::overlay::EmbeddedOverlay::new(ASSETS);
    project.set_extra_overlay_source(Some(embedded));
    Ok(())
}

pub(crate) fn build_engine(dirs: &HostDirs, gpu: Option<&GpuContext>) -> Result<Engine, String> {
    let mut project = Project::discover(&dirs.data_root, None).map_err(|e| format!("project discover: {e}"))?;
    project.clear_update_packs();
    install_embedded_overlays(&mut project)?;

    let fonts = font_bytes_list();
    if fonts.len() != 3 {
        return Err(format!("expected 3 embedded fonts, decoded {}", fonts.len()));
    }

    let patch = PatchSelection::parse("tunnel")?;
    let font = match yu_engine::engine::preferred_host_font_choice(&fonts) {
        FontChoice::HostFont(index) => {
            let primary_family = yu_font::families_from_bytes(&fonts[index])
                .into_iter()
                .next()
                .unwrap_or_else(|| DEFAULT_FONT_FAMILY_FALLBACK.to_string());
            FontChoice::Family(primary_family)
        }
        other => other,
    };

    let sys_root = dirs.data_root.clone();
    let mut tuning = yu_render::core::RenderTuning {
        prefetch: true,
        prefetch_mb: 192,
        asset_cache_mb: 256,
        snapshot_defer: true,
        pipeline_prewarm: true,
        text_gpu: false,
        ..yu_render::core::RenderTuning::default()
    };
    tuning.font_fallback = false;

    let yusub = if YUSUB_Z.is_empty() {
        None
    } else {
        Some(decompress_z(YUSUB_Z)?)
    };
    let subtitle_files: Vec<(Vec<u8>, Vec<u8>)> = SUBTITLES
        .iter()
        .map(|(rel, z)| Ok((rel.as_bytes().to_vec(), decompress_z(z)?)))
        .collect::<Result<Vec<_>, String>>()?;
    let subtitle_refs: Vec<(&[u8], &[u8])> = subtitle_files
        .iter()
        .map(|(n, b)| (n.as_slice(), b.as_slice()))
        .collect();
    let subtitle_store = yu_engine::subtitles::SubtitleStore::from_files(subtitle_refs);
    let options = EngineOptions {
        backend: if gpu.is_some() { Backend::Wgpu } else { Backend::Soft },
        gpu_backend: yu_render::wgpu::GpuBackend::Auto,
        gpu_context: gpu.cloned(),
        font_bytes: fonts,
        font,
        font_lock: false,
        host_fonts_only: true,
        warm_text: true,
        save_root: Some(dirs.save_dir.clone()),
        path_overrides: yu_engine::host_paths::HostPathOverrides {
            system_path: Some(sys_root.clone()),
            appdata_path: Some(dirs.save_dir.clone()),
            personal_path: Some(sys_root),
            project_path: None,
        },
        math3d_position_scale: Some(1.28),
        movie_backend: yu_model::event::MovieBackend::Builtin,
        patch,
        script_key: Some(SCRIPT_KEY),
        yusub,
        subtitle_store,
        local_time: yu_engine::host_clock::local_now(),
        tuning,
        ..EngineOptions::default()
    };

    let mut engine = Engine::new(project, options).map_err(|e| format!("engine init: {e}"))?;
    yu_host::create::prewarm_engine_assets(&mut engine).map_err(|e| format!("asset prewarm failed: {e}"))?;
    Ok(engine)
}

pub fn run(options: RunOptions) -> Result<(), String> {
    let _timer_guard = TimerResolutionGuard::acquire();
    let dirs = HostDirs::resolve(&options.launch)?;
    fs::create_dir_all(&dirs.support_dir).map_err(|e| format!("create {} failed: {e}", dirs.support_dir.display()))?;
    fs::create_dir_all(&dirs.save_dir).map_err(|e| format!("create {} failed: {e}", dirs.save_dir.display()))?;
    let _ = fs::remove_file(dirs.support_dir.join("error.txt"));
    let _ = fs::remove_file(dirs.support_dir.join("crash.txt"));
    let _ = fs::remove_file(dirs.support_dir.join("gpu-fallback.txt"));
    write_boot(&dirs, "01 directories ready");

    let mut window = WinWindow::create(WINDOW_TITLE, 1024, 768);
    if let Ok(icon_bytes) = decompress_z(ICON_JPG_Z)
        && let Ok(tex) = yu_render::core::texture::decode_asset(&icon_bytes, yu_render::core::RenderTuning::default())
    {
        window.set_app_icon_rgba(&tex.rgba, tex.width, tex.height);
        let tray_h = crate::cursor::scaled_icon_from_rgba(&tex.rgba, tex.width, tex.height, 32);
        window.tray.set_default_icon(tray_h);
    }
    window.set_title(WINDOW_TITLE);
    window.pump_once();
    write_boot(&dirs, "02 Win32 window created");

    let force_soft = std::env::args().any(|a| a == "--soft");

    let mut engine;
    let mut presenter;
    let mut soft_surface_cache: Option<std::sync::Arc<yu_render::core::Surface>> = None;
    let mut mode_note = String::new();

    if force_soft {
        write_boot(&dirs, "03S building Soft engine (--soft requested)");
        engine = build_engine(&dirs, None)?;
        let first = engine.tick().map_err(|e| format!("initial tick failed: {e}"))?;
        soft_surface_cache = Some(first.surface);
        let gdi = crate::gdi_present::GdiPresenter::new(window.hwnd_c_void())?;
        presenter = HostPresenter::Soft(gdi);
    } else {
        write_boot(&dirs, "02a creating D3D12 device");
        let dxc_ctx = bundled_dxc_path(&dirs).ok();
        let ctx_probe = crate::seh_guard::run_guarded(|| create_dx12_gpu_context(&dirs, dxc_ctx.clone()));
        let is_hardware = match &ctx_probe {
            Ok(ctx) => ctx.adapter_info.device_type != "cpu",
            Err(_) => false,
        };
        drop(ctx_probe);

        let mut built_gpu: Option<(Box<GpuContext>, Box<DxPresenter>, Engine)> = None;
        if is_hardware {
            write_boot(&dirs, "02b hardware D3D12 adapter found, building GPU engine");
            let attempt =
                crate::seh_guard::run_guarded(|| -> Result<(Box<GpuContext>, Box<DxPresenter>, Engine), String> {
                    let mut ctx = create_dx12_gpu_context(&dirs, dxc_ctx.clone())?;
                    ctx.text_storage = false;
                    ctx.error_file = Some(dirs.support_dir.join("gpu-error.txt"));
                    let (raw_display, raw_window) = window.surface_handles();
                    let presenter = DxPresenter::new(&ctx, raw_display, raw_window, window.client_size())?;
                    write_boot(&dirs, "03 swapchain created, prewarming GPU engine");
                    let mut engine = build_engine(&dirs, Some(&ctx))?;
                    for _ in 0..3 {
                        let frame = engine.tick().map_err(|e| format!("initial GPU tick failed: {e}"))?;
                        drop(frame);
                    }
                    write_boot(&dirs, "04 initial GPU frames rendered");
                    Ok((Box::new(ctx), Box::new(presenter), engine))
                });
            match attempt {
                Ok(v) => built_gpu = Some(v),
                Err(reason) => {
                    log::warn!("hardware GPU pipeline init failed, falling back to CPU composition on D3D12: {reason}");
                    let _ = std::fs::write(
                        dirs.support_dir.join("gpu-error.txt"),
                        format!(
                            "D3D12 GPU pipeline init failed (fell back to CPU composition + D3D12 present):\n{reason}\n"
                        ),
                    );
                    write_boot(&dirs, &format!("GPU fallback recorded: {reason}"));
                    mode_note.push_str(" (GPU 管线不可用，已使用 CPU 合成 + D3D12 上屏)");
                }
            }
        } else {
            write_boot(
                &dirs,
                "02b software D3D12 adapter (WARP): using CPU composition + D3D12 present",
            );
            mode_note.push_str(" (当前环境为软件 D3D12 适配器，使用 CPU 像素合成 + D3D12 画面上屏)");
        }

        if let Some((ctx, pres, eng)) = built_gpu {
            engine = eng;
            presenter = HostPresenter::Wgpu { ctx, presenter: pres };
        } else {
            let (ctx, pres, eng, surf) =
                create_cpu_composition_with_d3d12_present(&dirs, dxc_ctx, &window).map_err(|e| {
                    let _ = std::fs::write(
                        dirs.support_dir.join("gpu-error.txt"),
                        format!("D3D12 init failed:\n{e}\n"),
                    );
                    format!("D3D12 画面输出初始化失败：\n{e}")
                })?;
            engine = eng;
            soft_surface_cache = Some(surf);
            presenter = HostPresenter::D3d12CpuFrame {
                ctx: Box::new(ctx),
                presenter: pres,
            };
        }
    }

    let mode_label = match &presenter {
        HostPresenter::Wgpu { ctx, .. } => format!(
            "D3D12 GPU: {} ({:?}, 驱动 {} {}){}",
            ctx.adapter_info.name, ctx.backend, ctx.adapter_info.driver, ctx.adapter_info.driver_info, mode_note
        ),
        HostPresenter::D3d12CpuFrame { ctx, .. } => format!(
            "D3D12 上屏 + CPU 合成: {} (驱动 {}){}",
            ctx.adapter_info.name, ctx.adapter_info.driver, mode_note
        ),
        HostPresenter::Soft(_) => "渲染模式: CPU 软件渲染 (GDI, --soft)".to_string(),
    };
    crate::crash::set_context(&mode_label);
    log::info!("renderer mode: {mode_label}");
    window.set_title(WINDOW_TITLE);
    {
        let normal = decode_png_rgba(POINTER_NORMAL_Z);
        let click = decode_png_rgba(POINTER_CLICK_Z);
        window.install_builtin_cursors(normal, click);
    }
    if !options.no_audio {
        match WinAudio::new() {
            Ok(audio) => engine.attach_audio(Box::new(audio)),
            Err(e) => log::warn!("audio init failed, continuing without audio output: {e}"),
        }
    }
    window.pump_once();
    presenter.resize(window.client_size().0, window.client_size().1);
    match &mut presenter {
        HostPresenter::Wgpu { ctx, presenter } => {
            let _ = presenter.present_if_needed(ctx, &engine, true);
        }
        HostPresenter::D3d12CpuFrame { .. } => {
            let _ = presenter.present(&engine, soft_surface_cache.as_ref(), true, window.hwnd_c_void());
        }
        HostPresenter::Soft(_) => {}
    }
    window.show_initial_window();
    write_boot(&dirs, "05 engine ready window shown");

    if let Some(frames) = options.self_test_frames {
        let res = run_self_test(
            &mut window,
            &mut presenter,
            &mut engine,
            frames,
            options.screenshot.as_deref(),
        );
        match &res {
            Ok(()) => write_boot(&dirs, "99 self-test clean exit"),
            Err(e) => {
                let _ = fs::write(dirs.support_dir.join("error.txt"), e);
            }
        }
        return res;
    }

    let frame_interval = Duration::from_micros(16_666);
    let started = Instant::now();
    let mut next_frame = Instant::now();
    let mut input_state = input::HostInputState::default();
    let mut visibility = yu_host::cursor::PointerVisibility::new((512, 384));
    let mut sync = WindowSync::default();
    let mut user_close_requested = false;
    let mut present_failures = 0u32;
    let mut last_dpi_scale = window.dpi_scale();
    let mut last_soft_present = Instant::now() - Duration::from_millis(100);
    let mut force_present = true;

    while !input_state.quit {
        handle_engine_dialogs(&window, &mut engine);

        for event in window.poll_events() {
            if matches!(event, RawInputEvent::Quit) {
                user_close_requested = true;
            }
            input::apply_raw_event(&event, &mut window, &mut engine, &mut input_state);
        }
        if input_state.quit {
            if engine.lifecycle().is_terminal() {
                break;
            }
            engine.request_window_close();
            input_state.quit = false;
            input_state.release_all_held(&mut engine);
        }

        let tray_events = input_state.drain_tray_events();
        handle_tray_events(tray_events, &mut window, &mut engine, &mut sync);

        input_state.flush(&mut engine);

        let host_min = window.is_minimized();
        let want_bg = engine.background_exec_enabled();
        let foreground = window.app_active && !window.tray_hidden;
        if sync.background_exec != want_bg {
            sync.background_exec = want_bg;
            engine.set_window_host_state(
                0,
                yu_gfx::WindowHostState {
                    active: Some(foreground),
                    ..Default::default()
                },
            );
        }
        let forced_awake = sync.force_unpause_until.is_some_and(|until| Instant::now() < until);
        if forced_awake {
            window.app_active = true;
        } else {
            sync.force_unpause_until = None;
        }
        let pause_engine = (host_min || !foreground) && !want_bg && !forced_awake;
        if sync.engine_paused && !pause_engine {
            engine.reset_realtime_clock();
            force_present = true;
            next_frame = Instant::now();
        }
        sync.engine_paused = pause_engine;
        window.check_dpi_changed();

        if pause_engine {
            std::thread::sleep(Duration::from_millis(20));
            sync_window_with_engine(&mut window, &mut engine, &mut sync, Some(&mut input_state));
            let redraw = window.take_redraw_needed();
            if redraw && !window.is_minimized() && !window.tray_hidden {
                let (w, h) = window.client_size();
                presenter.resize(w, h);
                let _ = presenter.present(&engine, soft_surface_cache.as_ref(), true, window.hwnd_c_void());
            }
            continue;
        }

        let content_changed;
        match engine.tick_realtime() {
            Ok(frame) => {
                content_changed = frame.report.rendered;
                if matches!(presenter, HostPresenter::Soft(_) | HostPresenter::D3d12CpuFrame { .. }) {
                    soft_surface_cache = Some(frame.surface);
                }
            }
            Err(e) => {
                let msg = format!("engine tick failed: {e}\n\nscript errors: {:?}", engine.script_errors());
                write_boot(&dirs, &format!("FATAL tick: {msg}"));
                return Err(msg);
            }
        }
        let (wx, wy) = engine.take_mouse_warp();
        if wx.is_some() || wy.is_some() {
            let ec = engine.cursor();
            let gx = wx.unwrap_or(ec.0);
            let gy = wy.unwrap_or(ec.1);
            input_state.cursor = (gx, gy);
            input_state.last_sent_cursor = Some((gx, gy));
            engine.set_cursor(gx, gy);
            if window.cursor_in_client() {
                warp_game_cursor_to_client(&window, gx, gy, engine.viewport().width, engine.viewport().height);
            }
        }

        let lifecycle = engine.lifecycle();
        if lifecycle.restart() {
            log::info!("engine requested restart");
            engine.restart().map_err(|e| format!("engine restart failed: {e}"))?;
            presenter.reset_bindings();
            input_state.reset_held(&mut engine);
            next_frame = Instant::now();
            continue;
        } else if lifecycle.is_terminal() {
            let script_errs = engine.script_errors();
            log::error!("engine reached terminal lifecycle: {lifecycle:?} errors={script_errs:?}");
            write_boot(
                &dirs,
                &format!("TERMINAL lifecycle={lifecycle:?} script_errors={script_errs:?}"),
            );
            if !user_close_requested
                && (script_errs.is_empty()
                    || !matches!(lifecycle, yu_engine::engine::Lifecycle::Exited { restart: false }))
                && !script_errs.is_empty()
            {
                return Err(format!("游戏脚本运行异常终止：\n{}", script_errs.join("\n")));
            }
            break;
        }

        sync_window_with_engine(&mut window, &mut engine, &mut sync, Some(&mut input_state));

        let now_ms = started.elapsed().as_millis() as u64;
        let cursor = engine.cursor();
        let visible = visibility.visible(
            engine.input_settings(),
            cursor,
            |code| engine.input_counter(i64::from(code)).unwrap_or(0),
            now_ms,
        );
        let (kind, asset, _hx) = {
            let (k, a, h) = engine.mouse_cursor_command();
            (k, a, h.0)
        };
        if kind != sync.cursor_kind || asset != sync.cursor_asset {
            sync.cursor_kind = kind;
            sync.cursor_asset = asset;
            sync.cursor_custom = engine.custom_cursor_snapshot();
        }
        let left_down = input_state.key_states.get("MOUSE_L").copied().unwrap_or(false);
        let hand_hover = yu_host::cursor::pointer_hand(engine.input_settings(), engine.last_frame(), cursor);
        let click_state = kind != 1 && (left_down || hand_hover || kind == 11);
        let cur_dpi = window.dpi_scale();
        if (cur_dpi - last_dpi_scale).abs() > f64::EPSILON {
            last_dpi_scale = cur_dpi;
            window.rebuild_builtin_cursors();
        }
        window.update_cursor(visible, kind, sync.cursor_custom.as_ref(), click_state);

        let redraw = window.take_redraw_needed() || force_present;
        force_present = false;
        if !window.is_minimized() {
            let (w, h) = window.client_size();
            presenter.resize(w, h);
            match &mut presenter {
                HostPresenter::Soft(p) => {
                    if redraw || content_changed || last_soft_present.elapsed() >= Duration::from_millis(100) {
                        last_soft_present = Instant::now();
                        if let Some(surface) = soft_surface_cache.as_ref() {
                            p.present(window.hwnd_c_void(), &surface.rgba, surface.width, surface.height);
                        }
                    }
                }
                HostPresenter::D3d12CpuFrame { ctx, presenter } => {
                    if (content_changed || redraw || last_soft_present.elapsed() >= Duration::from_millis(33))
                        && let Some(surface) = soft_surface_cache.as_ref()
                    {
                        last_soft_present = Instant::now();
                        if let Err(e) = presenter.present_surface(ctx, surface) {
                            present_failures += 1;
                            log::warn!("D3D12 surface present failed ({present_failures}): {e}");
                        } else {
                            present_failures = 0;
                        }
                    }
                }
                HostPresenter::Wgpu { ctx, presenter } => {
                    if let Err(e) = presenter.present_if_needed(ctx, &engine, content_changed || redraw) {
                        present_failures += 1;
                        log::warn!("present failed ({present_failures}): {e}");
                        if present_failures >= 8 {
                            write_boot(&dirs, &format!("REBUILD D3D12 swapchain after present failures: {e}"));
                            let (rd, rw) = window.surface_handles();
                            match DxPresenter::new(ctx, rd, rw, window.client_size()) {
                                Ok(new_p) => {
                                    **presenter = new_p;
                                    present_failures = 0;
                                }
                                Err(rebuild_err) => {
                                    return Err(format!(
                                        "显卡渲染设备异常，重新创建交换链失败。\n\n原始错误：{e}\n重建错误：{rebuild_err}"
                                    ));
                                }
                            }
                        }
                    } else {
                        present_failures = 0;
                    }
                }
            }
        }

        next_frame = sleep_until_next_tick(next_frame, frame_interval);
    }

    window.force_cursor_visible();
    write_boot(&dirs, "99 clean exit");
    Ok(())
}
