use std::fs;
use std::io::Read;
use std::path::Path;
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
use yu_render::wgpu::DeviceOptions;
use yu_render::wgpu::GpuContext;

use crate::audio::WinAudio;
use crate::input;
use crate::paths::HostDirs;
use crate::paths::LaunchOptions;
use crate::present::DxPresenter;
use crate::window::RawInputEvent;
use crate::window::TrayEventKind;
use crate::window::WinWindow;

include!(concat!(env!("OUT_DIR"), "/embedded_assets.rs"));

pub const WINDOW_TITLE: &str = "Euphoria HD";
const DEFAULT_FONT_FAMILY_FALLBACK: &str = yu_engine::engine::DEFAULT_HOST_FONT_FAMILY;
const DXC_STAMP: &str = "dxc-1.8.2502-v2";

#[derive(Debug, Clone, Default)]
pub struct RunOptions {
    pub launch: LaunchOptions,
    pub self_test_frames: Option<u32>,
    pub screenshot: Option<PathBuf>,
    pub no_audio: bool,
}

fn decompress_z(bytes: &[u8]) -> Result<Vec<u8>, String> {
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

fn install_embedded_overlays(dirs: &HostDirs, project: &mut Project) -> Result<(), String> {
    let embedded = crate::overlay::EmbeddedOverlay::new(ASSETS);
    project.set_extra_overlay_source(Some(embedded));

    fs::create_dir_all(&dirs.patch_dir).map_err(|e| format!("create {} failed: {e}", dirs.patch_dir.display()))?;
    let sjis_bytes = decompress_z(SJIS_EXT_Z)?;
    let sjis_path = dirs.patch_dir.join("sjis_ext.bin");
    if fs::metadata(&sjis_path).map(|m| m.len()).ok() != Some(sjis_bytes.len() as u64) || !sjis_path.is_file() {
        fs::write(&sjis_path, &sjis_bytes).map_err(|e| format!("write sjis_ext.bin failed: {e}"))?;
    }
    let legacy_tr = dirs.patch_dir.join("translate.json");
    let _ = fs::remove_file(legacy_tr);
    project.set_patch_root(Some(dirs.patch_dir.clone()));
    Ok(())
}

fn build_engine(dirs: &HostDirs, gpu: Option<&GpuContext>) -> Result<Engine, String> {
    let mut project = Project::discover(&dirs.data_root, None).map_err(|e| format!("project discover: {e}"))?;
    project.clear_update_packs();
    install_embedded_overlays(dirs, &mut project)?;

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

    let translate_bytes = decompress_z(TRANSLATE_JSON_Z)?;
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
        translate: None,
        translate_bytes: Some(translate_bytes),
        subtitle_store,
        local_time: yu_engine::host_clock::local_now(),
        true_names: dirs.true_names,
        tuning,
        ..EngineOptions::default()
    };

    let mut engine = Engine::new(project, options).map_err(|e| format!("engine init: {e}"))?;
    yu_host::create::prewarm_engine_assets(&mut engine).map_err(|e| format!("asset prewarm failed: {e}"))?;
    Ok(engine)
}

#[derive(Default)]
struct WindowSync {
    force_unpause_until: Option<Instant>,
    last_tray_enabled: bool,
    last_title_set: Option<String>,
    cursor_kind: i64,
    cursor_asset: Vec<u8>,
    cursor_custom: Option<(u32, u32, Vec<u8>, u32, u32)>,
    engine_paused: bool,
    background_exec: bool,
}

fn sync_window_with_engine(
    window: &mut WinWindow,
    engine: &mut Engine,
    sync: &mut WindowSync,
    input_state: Option<&mut HostInputState>,
) {
    if let Some((vw, vh)) = engine
        .gfx_state()
        .map(|g| (g.config.viewport.width, g.config.viewport.height))
    {
        window.last_logical_size = (vw, vh);
        window.set_logical_size(vw, vh);
    }
    if let Some((resize_en, fs_btn)) = engine
        .last_frame()
        .and_then(|f| f.windows.iter().find(|w| w.number == 0).cloned())
        .map(|w| (w.resize_enabled, w.fullscreen_button))
        .or_else(|| {
            engine
                .main_window_state()
                .map(|w| (w.resize_enabled, w.fullscreen_button))
        })
    {
        window.set_frame_options(resize_en != 0, fs_btn != 0);
    }
    let req = yu_host::window_sync::take_main_window_requests(engine);
    if let Some(mode) = req.minimize {
        window.apply_minimize_mode(mode);
        if mode != 0
            && let Some(state) = input_state
        {
            state.release_all_held(engine);
        }
    }
    if let Some(max) = req.maximize {
        window.set_maximized(max);
    }
    if let Some((cw, ch)) = yu_host::window_sync::resolve_client_resize(
        req.resize,
        yu_host::window_sync::WindowResizeContext {
            current: window.client_size_logical(),
            logical: window.last_logical_size,
            fullscreen: window.fullscreen_flag(),
            maximized: window.is_maximized(),
        },
    ) {
        window.set_client_size(cw, ch);
    }
    if let Some((x, y)) = req.pos {
        window.set_logical_position(x, y);
    }
    if req.focus {
        window.focus_window();
    }
    if let Some((count, timeout)) = req.flash {
        window.flash_window(count, timeout);
    }

    let win_state = engine
        .last_frame()
        .and_then(|f| f.windows.iter().find(|w| w.number == 0).cloned())
        .or_else(|| engine.main_window_state());

    if let Some(ws) = &win_state {
        if (ws.fullscreen != 0) != window.fullscreen_flag() {
            window.set_fullscreen(ws.fullscreen != 0);
        }
        yu_host::window_sync::report_host_window_state(
            engine,
            yu_host::window_sync::HostStateSnapshot {
                minimized: window.is_minimized(),
                maximized: window.is_maximized(),
                active: window.app_active && !window.tray_hidden,
                client_size: window.client_size(),
                pos: window.outer_pos(),
            },
        );
    }

    let desired_title = yu_host::tray::window_title_for(engine, WINDOW_TITLE);
    if sync.last_title_set.as_deref() != Some(desired_title.as_str()) {
        window.set_title(&desired_title);
        sync.last_title_set = Some(desired_title);
    }

    let tray = engine.tray_state().unwrap_or_default();
    if tray.enabled {
        let tip: &[u8] = if tray.name.is_empty() {
            WINDOW_TITLE.as_bytes()
        } else {
            tray.name.as_slice()
        };
        window.tray.sync(true, tip, None);
    } else if sync.last_tray_enabled {
        window.tray.remove_icon();
    }
    sync.last_tray_enabled = tray.enabled;

    for (menu_id, _context) in engine.take_menu_popup_requests() {
        let root = menu_id.unwrap_or_else(|| tray.menu_id.clone());
        show_engine_menu(window, engine, &root);
    }
}

fn show_engine_menu(window: &mut WinWindow, engine: &mut Engine, root_id: &[u8]) {
    let root = yu_host::tray::menu_root(root_id);
    let items = engine.menu_items_for(&root);
    if let Some(res) = window.tray.show_menu(&items, &|id| engine.menu_items_for(id)) {
        if res.restore_direct {
            restore_game_window_now(window, engine);
        } else if let Some(code) = res.command {
            log::info!("menu selected code={code}");
            engine.set_menu_code(code);
        }
    }
}

fn restore_from_tray_direct(engine: &mut Engine) {
    yu_host::tray::restore_from_tray(engine);
}

fn restore_game_window_now_with_sync(window: &mut WinWindow, engine: &mut Engine, sync: &mut WindowSync) {
    sync.force_unpause_until = Some(Instant::now() + Duration::from_millis(2000));
    restore_game_window_now(window, engine);
}

pub(crate) fn restore_game_window_now(window: &mut WinWindow, engine: &mut Engine) {
    let in_tray = window.tray_hidden || window.is_minimized() || engine.tray_state().is_some_and(|t| t.enabled);
    window.restore_from_tray_window();
    window.focus_window();
    window.request_redraw();
    if in_tray {
        restore_from_tray_direct(engine);
        engine.set_window_host_state(
            0,
            yu_gfx::WindowHostState {
                minimized: Some(false),
                active: Some(true),
                ..Default::default()
            },
        );
    }
}

fn handle_tray_events(events: Vec<TrayEventKind>, window: &mut WinWindow, engine: &mut Engine, sync: &mut WindowSync) {
    for ev in events {
        match ev {
            TrayEventKind::LeftUp | TrayEventKind::LeftDown | TrayEventKind::DoubleClick => {
                if !window.tray.try_mark_activate() {
                    continue;
                }
                let in_tray =
                    window.tray_hidden || window.is_minimized() || engine.tray_state().is_some_and(|t| t.enabled);
                if in_tray {
                    restore_game_window_now(window, engine);
                } else {
                    window.restore_from_tray_window();
                    window.focus_window();
                }
            }
            TrayEventKind::ContextMenu => {
                let root = engine.tray_state().map_or_else(
                    || yu_host::tray::menu_root(&[]),
                    |t| yu_host::tray::menu_root(&t.menu_id),
                );
                if let Some(res) = {
                    let items = engine.menu_items_for(&root);
                    window.tray.show_menu(&items, &|id| engine.menu_items_for(id))
                } {
                    if res.restore_direct {
                        restore_game_window_now_with_sync(window, engine, sync);
                    } else if let Some(code) = res.command {
                        log::info!("tray menu selected code={code}");
                        engine.set_menu_code(code);
                    }
                }
            }
        }
    }
}

fn handle_engine_dialogs(window: &WinWindow, engine: &mut Engine) {
    if engine.pending_dialogs().is_empty() {
        return;
    }
    let tunnel = engine.text_tunnel();
    while let Some(request) = engine.pending_dialogs().first().cloned() {
        let answer = window.present_dialog_with_tunnel(&request, tunnel.as_ref());
        let mut text_bytes = answer
            .text
            .as_deref()
            .and_then(|t| request.codec.encode(t, b"dialog-answer").ok());
        if request.requires_text() && text_bytes.is_none() {
            text_bytes = Some(Vec::new());
        }
        if let Err(e) = engine.answer_dialog(request.id, answer.button, text_bytes.as_deref()) {
            log::warn!("answer_dialog failed: {e}");
            break;
        }
    }
}

fn is_software_adapter(info: &wgpu::AdapterInfo) -> bool {
    if info.device_type == wgpu::DeviceType::Cpu {
        return true;
    }
    let n = info.name.to_ascii_lowercase();
    n.contains("warp")
        || n.contains("basic render")
        || n.contains("llvmpipe")
        || n.contains("swiftshader")
        || n.contains("software")
}

fn pick_dx12_adapter_names() -> (Vec<String>, Vec<String>) {
    let backends = wgpu::Backends::DX12;
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = backends;
    let instance = wgpu::Instance::new(desc);
    let adapters = pollster::block_on(instance.enumerate_adapters(backends));
    let mut hardware = Vec::new();
    let mut software = Vec::new();
    for adapter in &adapters {
        let info = adapter.get_info();
        log::info!("D3D12 candidate adapter: {} type={:?}", info.name, info.device_type);
        if is_software_adapter(&info) {
            software.push(info.name);
        } else {
            hardware.push(info.name);
        }
    }
    (hardware, software)
}

static PRELOADED_DXC: std::sync::OnceLock<Result<std::path::PathBuf, String>> = std::sync::OnceLock::new();

fn bundled_dxc_path(dirs: &HostDirs) -> Result<std::path::PathBuf, String> {
    if DXCOMPILER_DLL_Z.is_empty() || DXIL_DLL_Z.is_empty() {
        return Err("bundled dxcompiler.dll not embedded".to_string());
    }
    if let Some(res) = PRELOADED_DXC.get() {
        return res.clone();
    }
    let res = (|| -> Result<std::path::PathBuf, String> {
        let dir = dirs.support_dir.join("d3d");
        fs::create_dir_all(&dir).map_err(|e| format!("create d3d cache dir failed: {e}"))?;
        let dxc_path = dir.join("dxcompiler.dll");
        let dxil_path = dir.join("dxil.dll");
        let stamp_path = dir.join(".stamp");
        let stamp_ok = fs::read_to_string(&stamp_path).ok().as_deref() == Some(DXC_STAMP)
            && dxc_path.is_file()
            && dxil_path.is_file();
        if !stamp_ok {
            let dxil_bytes = decompress_z(DXIL_DLL_Z)?;
            let dxc_bytes = decompress_z(DXCOMPILER_DLL_Z)?;
            fs::write(&dxil_path, &dxil_bytes).map_err(|e| format!("write dxil.dll failed: {e}"))?;
            fs::write(&dxc_path, &dxc_bytes).map_err(|e| format!("write dxcompiler.dll failed: {e}"))?;
            fs::write(&stamp_path, DXC_STAMP).map_err(|e| format!("write d3d stamp failed: {e}"))?;
        }
        preload_dll(&dxil_path)?;
        preload_dll(&dxc_path)?;
        Ok(dxc_path)
    })();
    let _ = PRELOADED_DXC.set(res.clone());
    res
}

fn preload_dll(path: &std::path::Path) -> Result<(), String> {
    #[cfg(not(windows))]
    let _ = path;
    #[cfg(windows)]
    // SAFETY: wide is a NUL-terminated UTF-16 path buffer that stays alive across the synchronous LoadLibraryW call.
    unsafe {
        let wide: Vec<u16> = path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: wide is a NUL-terminated UTF-16 path to a staged DLL kept alive for the synchronous LoadLibraryW
        // call.
        let h = windows_sys::Win32::System::LibraryLoader::LoadLibraryW(wide.as_ptr());
        if h.is_null() {
            let err = windows_sys::Win32::Foundation::GetLastError();
            return Err(format!(
                "LoadLibraryW failed for {} (win32 error {err})",
                path.display()
            ));
        }
    }
    Ok(())
}

fn create_gpu_context_with(dxc_path: Option<std::path::PathBuf>, adapter_name: &str) -> Result<GpuContext, String> {
    GpuContext::new(&DeviceOptions {
        backends: Some(wgpu::Backends::DX12),
        adapter_name: Some(adapter_name.to_string()),
        dxc_compiler_path: dxc_path,
        ..DeviceOptions::default()
    })
    .map_err(|e| format!("D3D12 adapter={adapter_name}: {e}"))
}

fn create_cpu_composition_with_d3d12_present(
    dirs: &HostDirs,
    dxc_path: Option<std::path::PathBuf>,
    window: &WinWindow,
) -> Result<
    (
        GpuContext,
        Box<DxPresenter>,
        Engine,
        std::sync::Arc<yu_render::core::Surface>,
    ),
    String,
> {
    crate::seh_guard::run_guarded(|| -> Result<(GpuContext, Box<DxPresenter>, Engine, std::sync::Arc<yu_render::core::Surface>), String> {
        let mut ctx = create_dx12_gpu_context(dirs, dxc_path.clone())?;
        ctx.text_storage = false;
        ctx.error_file = Some(dirs.support_dir.join("gpu-error.txt"));
        let (raw_display, raw_window) = window.surface_handles();
        let presenter = DxPresenter::new(&ctx, raw_display, raw_window, window.client_size())?;
        let mut engine = build_engine(dirs, None)?;
        let first = engine.tick().map_err(|e| format!("initial CPU composition tick failed: {e}"))?;
        Ok((ctx, Box::new(presenter), engine, first.surface))
    })
}

fn create_dx12_gpu_context(_dirs: &HostDirs, dxc_path: Option<std::path::PathBuf>) -> Result<GpuContext, String> {
    let (hardware, software) = pick_dx12_adapter_names();
    let mut last_err = String::new();
    for adapter_name in hardware.iter().chain(software.iter()) {
        match create_gpu_context_with(dxc_path.clone(), adapter_name) {
            Ok(ctx) => {
                log::info!(
                    "using D3D12 adapter: {} ({:?})",
                    ctx.adapter_info.name,
                    ctx.adapter_info.device_type
                );
                return Ok(ctx);
            }
            Err(e) => {
                log::warn!("D3D12 adapter init failed: {e}");
                last_err = e;
            }
        }
    }
    if last_err.is_empty() {
        last_err = "no D3D12 adapter found".to_string();
    }
    Err(format!("D3D12 设备初始化失败：{last_err}"))
}

#[derive(Default)]
struct HostInputState {
    input: yu_host::input::HostInputBuffer,
    tray_events: Vec<TrayEventKind>,
}

impl std::ops::Deref for HostInputState {
    type Target = yu_host::input::HostInputBuffer;
    fn deref(&self) -> &Self::Target {
        &self.input
    }
}

impl std::ops::DerefMut for HostInputState {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.input
    }
}

impl HostInputState {
    fn drain_tray_events(&mut self) -> Vec<TrayEventKind> {
        std::mem::take(&mut self.tray_events)
    }
}

fn apply_raw_event(event: &RawInputEvent, window: &mut WinWindow, engine: &mut Engine, state: &mut HostInputState) {
    match event {
        RawInputEvent::Quit => {
            state.quit = true;
        }
        RawInputEvent::FocusLost => state.release_all_held(engine),
        RawInputEvent::AppActiveState(active) => {
            window.app_active = *active;
            if !active {
                state.release_all_held(engine);
            }
        }
        RawInputEvent::HostMinimizeButton => {
            engine.request_window_minimize();
        }
        RawInputEvent::HostMaximizeToggle => {
            window.apply_toggle_maximize();
        }
        RawInputEvent::HostRestoreButton => {
            window.set_maximized(false);
        }
        RawInputEvent::WindowMinimizedState(min) => {
            if !*min {
                window.tray_hidden = false;
                engine.set_window_host_state(
                    0,
                    yu_gfx::WindowHostState {
                        minimized: Some(false),
                        ..Default::default()
                    },
                );
            } else {
                engine.set_window_host_state(
                    0,
                    yu_gfx::WindowHostState {
                        minimized: Some(true),
                        ..Default::default()
                    },
                );
            }
        }
        RawInputEvent::WindowActiveState(_) => {}
        RawInputEvent::HostMenuCommand(id) => {
            if *id == i64::from(crate::window::IDM_RESET_WINDOW_SIZE) {
                window.reset_to_default_size();
                let (w, h) = window.client_size_logical();
                engine.set_window_host_state(
                    0,
                    yu_gfx::WindowHostState {
                        client_size: Some(yu_gfx::SizeU32 { width: w, height: h }),
                        ..Default::default()
                    },
                );
            } else {
                engine.set_menu_code(*id);
            }
        }
        RawInputEvent::Tray(kind) => {
            state.tray_events.push(match kind {
                TrayEventKind::LeftDown => TrayEventKind::LeftDown,
                TrayEventKind::LeftUp => TrayEventKind::LeftUp,
                TrayEventKind::DoubleClick => TrayEventKind::DoubleClick,
                TrayEventKind::ContextMenu => TrayEventKind::ContextMenu,
            });
        }
        RawInputEvent::Key { vk, down, repeat } => {
            if let Some(name) = input::button_name_for_vk(*vk) {
                state.press_key_filtered(&name, *down, *repeat);
            }
        }
        RawInputEvent::MouseMoved { point } => {
            let (vw, vh) = window.client_size();
            let vp = engine.viewport();
            if let Some(pos) =
                input::client_point_to_game(point.x, point.y, f64::from(vw), f64::from(vh), vp.width, vp.height)
            {
                state.set_cursor(pos);
            }
        }
        RawInputEvent::MouseButton { button, down, point } => {
            let (vw, vh) = window.client_size();
            let vp = engine.viewport();
            if let Some(pos) =
                input::client_point_to_game(point.x, point.y, f64::from(vw), f64::from(vh), vp.width, vp.height)
            {
                state.set_cursor(pos);
            }
            state.update_key_state(button, *down);
        }
        RawInputEvent::Wheel { delta } => {
            let count = (delta.unsigned_abs() as i32 / 120).clamp(1, 6) as usize;
            state.queue_scroll(*delta > 0, count);
        }
        RawInputEvent::ClosePopupMenu => {}
    }
}

enum HostPresenter {
    Wgpu {
        ctx: Box<GpuContext>,
        presenter: Box<DxPresenter>,
    },
    D3d12CpuFrame {
        ctx: Box<GpuContext>,
        presenter: Box<DxPresenter>,
    },
    Soft(crate::gdi_present::GdiPresenter),
}

impl HostPresenter {
    fn resize(&mut self, w: u32, h: u32) {
        match self {
            Self::Wgpu { ctx, presenter } | Self::D3d12CpuFrame { ctx, presenter } => {
                presenter.resize(&ctx.device, w, h);
            }
            Self::Soft(_) => {}
        }
    }

    fn reset_bindings(&mut self) {
        match self {
            Self::Wgpu { presenter, .. } | Self::D3d12CpuFrame { presenter, .. } => {
                presenter.reset_bindings();
            }
            Self::Soft(_) => {}
        }
    }

    fn present(
        &mut self,
        engine: &Engine,
        last_surface: Option<&std::sync::Arc<yu_render::core::Surface>>,
        content_changed: bool,
        hwnd: *mut std::ffi::c_void,
    ) -> Result<(), String> {
        match self {
            Self::Wgpu { ctx, presenter } => {
                presenter.present_if_needed(ctx.as_ref(), engine, content_changed)?;
                Ok(())
            }
            Self::D3d12CpuFrame { ctx, presenter } => {
                if let Some(surface) = last_surface {
                    presenter.present_surface(ctx.as_ref(), surface)?;
                }
                Ok(())
            }
            Self::Soft(presenter) => {
                if let Some(surface) = last_surface {
                    presenter.present(hwnd, &surface.rgba, surface.width, surface.height);
                }
                Ok(())
            }
        }
    }

    fn save_screenshot(
        &self,
        engine: &Engine,
        last_surface: Option<&std::sync::Arc<yu_render::core::Surface>>,
        path: &Path,
    ) -> Result<(), String> {
        match self {
            Self::Wgpu { ctx, .. } => save_screen_target(ctx.as_ref(), engine, path),
            Self::D3d12CpuFrame { .. } | Self::Soft(_) => {
                let surface = last_surface.ok_or_else(|| "no rendered frame surface available".to_string())?;
                yu_render::core::png::write_png(path, surface)
                    .map_err(|e| format!("write screenshot {}: {e}", path.display()))
            }
        }
    }
}

fn save_screen_target(ctx: &GpuContext, engine: &Engine, path: &Path) -> Result<(), String> {
    let (_id, width, height, texture) = engine
        .wgpu_renderer()
        .and_then(|r| r.screen_target())
        .ok_or_else(|| "engine has no GPU screen target".to_string())?;
    let rgba = yu_render::wgpu::readback::dump_texture(ctx, texture, width, height)
        .map_err(|e| format!("read GPU screen target: {e}"))?;
    let surface = yu_render::core::Surface { width, height, rgba };
    yu_render::core::png::write_png(path, &surface).map_err(|e| format!("write screenshot {}: {e}", path.display()))?;
    Ok(())
}

struct TimerResolutionGuard;

impl TimerResolutionGuard {
    fn acquire() -> Self {
        #[cfg(windows)]
        // SAFETY: timeBeginPeriod adjusts process timer resolution without touching pointers and pairs with
        // timeEndPeriod in Drop.
        unsafe {
            windows_sys::Win32::Media::timeBeginPeriod(1);
        }
        Self
    }
}

impl Drop for TimerResolutionGuard {
    fn drop(&mut self) {
        #[cfg(windows)]
        // SAFETY: timeEndPeriod balances the timeBeginPeriod(1) call made in TimerResolutionGuard::acquire.
        unsafe {
            windows_sys::Win32::Media::timeEndPeriod(1);
        }
    }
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
    let mut input_state = HostInputState::default();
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
            apply_raw_event(&event, &mut window, &mut engine, &mut input_state);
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

fn sleep_until_next_tick(target: Instant, interval: Duration) -> Instant {
    let now = Instant::now();
    if now >= target {
        let behind = now.saturating_duration_since(target);
        if behind > interval {
            return now + interval;
        }
        return target + interval;
    }
    loop {
        let remaining = target.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        if remaining > Duration::from_millis(2) {
            std::thread::sleep(remaining - Duration::from_millis(2));
        } else {
            std::hint::spin_loop();
            if remaining > Duration::from_micros(200) {
                std::thread::yield_now();
            }
        }
    }
    let after = Instant::now();
    if after > target + interval {
        after + interval
    } else {
        target + interval
    }
}

fn warp_game_cursor_to_client(window: &WinWindow, gx: i64, gy: i64, game_w: u32, game_h: u32) {
    let (vw, vh) = window.client_size();
    let rect = input::fit_viewport(f64::from(vw), f64::from(vh), f64::from(game_w), f64::from(game_h));
    let nx = (gx as f64 + 0.5) / f64::from(game_w.max(1));
    let ny = (gy as f64 + 0.5) / f64::from(game_h.max(1));
    let x = (rect.x + nx * rect.width).round() as i32;
    let y = (rect.y + ny * rect.height).round() as i32;
    window.warp_cursor_client(x, y);
}

fn write_boot(dirs: &HostDirs, stage: &str) {
    let _ = fs::create_dir_all(&dirs.support_dir);
    let _ = fs::write(dirs.support_dir.join("boot.txt"), format!("{stage}\n"));
}

fn run_self_test(
    window: &mut WinWindow,
    presenter: &mut HostPresenter,
    engine: &mut Engine,
    frames: u32,
    screenshot: Option<&Path>,
) -> Result<(), String> {
    let total = if screenshot.is_some() {
        frames.saturating_add(600).max(600)
    } else {
        frames
    };
    let mut sync = WindowSync::default();
    for i in 0..total {
        handle_engine_dialogs(window, engine);
        window.pump_once();
        let last_surface = Some(
            engine
                .tick()
                .map_err(|e| format!("self-test tick {i} failed: {e}"))?
                .surface,
        );
        sync_window_with_engine(window, engine, &mut sync, None);
        if i % 5 == 0 || i + 1 == total {
            let (w, h) = window.client_size();
            presenter.resize(w, h);
            presenter.present(engine, last_surface.as_ref(), true, window.hwnd_c_void())?;
        }
        if let Some(path) = screenshot.filter(|_| i + 1 == total) {
            if let HostPresenter::Wgpu { ctx, .. } = presenter {
                save_screen_target(ctx.as_ref(), engine, path)?;
            } else {
                presenter.save_screenshot(engine, last_surface.as_ref(), path)?;
            }
        }
        std::thread::sleep(Duration::from_millis(12));
    }
    println!("self-test ok: frames={total} layers={}", engine.last_report().layers);
    Ok(())
}

fn decode_png_rgba(zbytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let png = decompress_z(zbytes).ok()?;
    let tex = yu_render::core::png::decode_texture(&png).ok()?;
    Some((tex.width, tex.height, tex.rgba))
}
