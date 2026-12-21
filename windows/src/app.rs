use std::collections::BTreeMap;
use std::collections::VecDeque;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use flate2::read::ZlibDecoder;
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};
use yu_engine::SCRIPT_KEY;
use yu_engine::engine::Backend;
use yu_engine::engine::Engine;
use yu_engine::engine::EngineOptions;
use yu_engine::engine::FontChoice;
use yu_engine::patch::PatchSelection;
use yu_engine::project::Project;
use yu_format::Codec;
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
use crate::window::icon_from_rgba;

include!(concat!(env!("OUT_DIR"), "/embedded_assets.rs"));

pub const WINDOW_TITLE: &str = "Euphoria HD";
const FONT_NAMES: [&str; 3] = ["MiSans VF", "OPPO Sans 4.0", "OPPO Serif SC"];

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
    dec.read_to_end(&mut out).map_err(|e| format!("zlib decompress failed: {e}"))?;
    Ok(out)
}

pub fn font_bytes_list() -> Vec<Arc<Vec<u8>>> {
    [MISANS_Z, OPPOSANS_Z, OPPOSERIF_Z]
        .iter()
        .filter_map(|z| decompress_z(z).ok())
        .map(|b| Arc::new(b))
        .collect()
}

fn install_embedded_overlays(dirs: &HostDirs, project: &mut Project) -> Result<(), String> {
    for (rel, z) in ASSETS {
        let bytes = decompress_z(z)?;
        let key = rel.replace('/', "\\");
        project
            .overlay()
            .insert(key.as_bytes(), bytes)
            .map_err(|d| format!("overlay insert {rel} failed: {d}"))?;
    }

    fs::create_dir_all(&dirs.patch_dir).map_err(|e| format!("create {} failed: {e}", dirs.patch_dir.display()))?;


    let translate_json = decompress_z(TRANSLATE_JSON_Z)?;
    let translate_path = dirs.patch_dir.join("translate.json");
    let need_tr = fs::metadata(&translate_path).map(|m| m.len()).ok() != Some(translate_json.len() as u64);
    if need_tr || !translate_path.is_file() {
        fs::write(&translate_path, &translate_json).map_err(|e| format!("write translate.json failed: {e}"))?;
    }
    let sjis_bytes = decompress_z(SJIS_EXT_Z)?;
    let sjis_path = dirs.patch_dir.join("sjis_ext.bin");
    if fs::metadata(&sjis_path).map(|m| m.len()).ok() != Some(sjis_bytes.len() as u64) || !sjis_path.is_file() {
        fs::write(&sjis_path, &sjis_bytes).map_err(|e| format!("write sjis_ext.bin failed: {e}"))?;
    }
    project.set_patch_root(Some(dirs.patch_dir.clone()));
    Ok(())
}

fn build_engine(dirs: &HostDirs, ctx: &GpuContext, opts: &RunOptions) -> Result<Engine, String> {
    let mut project = Project::discover(&dirs.data_root, None).map_err(|e| format!("project discover: {e}"))?;
    project.clear_update_packs();
    install_embedded_overlays(dirs, &mut project)?;

    if std::env::var_os("EUPHORIA_FONT_FAMILIES").is_some() {
        unsafe { std::env::remove_var("EUPHORIA_FONT_FAMILIES") };
    }

    let fonts = font_bytes_list();
    if fonts.len() != 3 {
        return Err(format!("expected 3 embedded fonts, decoded {}", fonts.len()));
    }

    let patch = PatchSelection::parse("tunnel")?;
    let primary_family = yu_font::families_from_bytes(&fonts[0])
        .into_iter()
        .next()
        .unwrap_or_else(|| FONT_NAMES[0].to_string());

    let sys_root = dirs.data_root.clone();
    let mut tuning = yu_render::core::RenderTuning {
        prefetch: true,
        prefetch_mb: 192,
        asset_cache_mb: 256,
        snapshot_defer: true,
        bilinear_scale: true,
        ..yu_render::core::RenderTuning::default()
    };
    tuning.font_fallback = false;

    let translate_bytes = decompress_z(TRANSLATE_JSON_Z)?;
    let subtitle_files: Vec<(Vec<u8>, Vec<u8>)> = SUBTITLES
        .iter()
        .map(|(rel, z)| Ok((rel.as_bytes().to_vec(), decompress_z(z)?)))
        .collect::<Result<Vec<_>, String>>()?;
    let subtitle_refs: Vec<(&[u8], &[u8])> = subtitle_files.iter().map(|(n, b)| (n.as_slice(), b.as_slice())).collect();
    let subtitle_store = yu_engine::subtitles::SubtitleStore::from_files(subtitle_refs);
    let options = EngineOptions {
        backend: Backend::Wgpu,
        gpu_backend: yu_render::wgpu::GpuBackend::Auto,
        gpu_context: Some(ctx.clone()),
        font_bytes: fonts,
        font: FontChoice::Family(primary_family),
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
    let _ = opts;
    prewarm_sound(&mut engine);
    prewarm_ui_assets(&mut engine);
    Ok(engine)
}

fn prewarm_sound(engine: &mut Engine) {
    let mut keys: Vec<Vec<u8>> = (1..=6).map(|i| format!("SE/SYS{i:03}").into_bytes()).collect();
    keys.push(b"bgm/op".to_vec());
    if let Err(e) = engine.prewarm_sound(keys) {
        log::warn!("sound prewarm failed: {e}");
    }
}

fn prewarm_ui_assets(engine: &mut Engine) {
    if let Some(renderer) = engine.wgpu_renderer_mut() {
        let keys: Vec<Vec<u8>> = [
            "cgsys/wide_left",
            "cgsys/wide_right",
            "cgsys/title/back_43",
            "cgsys/title/back_53",
        ]
        .into_iter()
        .map(|s| s.as_bytes().to_vec())
        .collect();
        renderer.queue_warm_uploads(keys);
    }
}

struct WindowSync {
    last_tray_enabled: bool,
    tray_icon_cache: Option<(Vec<u8>, HICON)>,
    last_client_size: (u32, u32),
    last_pos: (i64, i64),
    last_caption: String,
    cursor_kind: i64,
    cursor_asset: Vec<u8>,
    cursor_custom: Option<(u32, u32, Vec<u8>, u32, u32)>,
    engine_paused: bool,
    background_exec: bool,
}

impl Default for WindowSync {
    fn default() -> Self {
        Self {
            last_tray_enabled: false,
            tray_icon_cache: None,
            last_client_size: (1024, 768),
            last_pos: (0, 0),
            last_caption: String::new(),
            cursor_kind: 0,
            cursor_asset: Vec::new(),
            cursor_custom: None,
            engine_paused: false,
            background_exec: false,
        }
    }
}

fn sync_window_with_engine(
    window: &mut WinWindow,
    engine: &mut Engine,
    sync: &mut WindowSync,
) {
    if let Some((vw, vh)) = engine.gfx_state().map(|g| (g.config.viewport.width, g.config.viewport.height)) {
        window.last_logical_size = (vw, vh);
        window.set_logical_size(vw, vh);
    }
    if let Some((resize_en, fs_btn)) = engine
        .last_frame()
        .and_then(|f| f.windows.iter().find(|w| w.number == 0).cloned())
        .map(|w| (w.resize_enabled, w.fullscreen_button))
        .or_else(|| engine.main_window_state().map(|w| (w.resize_enabled, w.fullscreen_button)))
    {
        window.set_frame_options(resize_en != 0, fs_btn != 0);
    }
    let (min_req, max_req, resize_req, pos_req, focus_req, flash_req) = engine
        .take_window_host_requests()
        .into_iter()
        .find(|w| w.number == 0)
        .map_or((None, None, None, None, false, None), |w| {
            (w.minimize_req, w.maximize_req, w.client_resize_req, w.pos_req, w.focus_req, w.flash_req)
        });

    if let Some(mode) = min_req {
        window.apply_minimize_mode(mode);
        if mode != 0 {
            if let Some(input_state_ptr) = INPUT_RELEASE_HOOK.with(|h| *h.borrow()) {
                unsafe { (*input_state_ptr).release_all_held(engine) };
            }
        }
    }
    if let Some(max) = max_req {
        window.set_maximized(max);
    }
    if let Some((cw, ch)) = resize_req {
        if !window.fullscreen_flag() && !window.is_maximized() {
            let cur = window.client_size();
            let lw = window.last_logical_size.0.max(1);
            let lh = window.last_logical_size.1.max(1);
            let target = match (cw, ch) {
                (Some(w), Some(h)) => (w, h),
                (Some(w), None) => (w, (u64::from(lh) * u64::from(w) / u64::from(lw)) as u32),
                (None, Some(h)) => ((u64::from(lw) * u64::from(h) / u64::from(lh)) as u32, h),
                (None, None) => cur,
            };
            let target = (target.0.max(128), target.1.max(16));
            if target != cur {
                window.set_client_size(target.0, target.1);
            }
        }
    }
    if let Some((x, y)) = pos_req {
        window.move_to(x, y);
    }
    if focus_req {
        window.focus_window();
    }
    if let Some((count, timeout)) = flash_req {
        window.flash_window(count, timeout);
    }

    let win_state = engine
        .last_frame()
        .and_then(|f| f.windows.iter().find(|w| w.number == 0).cloned())
        .or_else(|| engine.main_window_state());

    if let Some(ws) = &win_state {
        let host_min = window.is_minimized();
        if (ws.fullscreen != 0) != window.fullscreen_flag() {
            window.set_fullscreen(ws.fullscreen != 0);
        }

        let cw = window.client_size();
        let real_pos = window.outer_pos();
        let real_max = window.is_maximized();
        let real_foreground = window.is_foreground();

        let mut hs = yu_gfx::WindowHostState {
            minimized: Some(host_min),
            maximized: Some(real_max),
            fullscreen: None,
            caption: None,
            active: Some(real_foreground),
            client_size: Some(yu_gfx::SizeU32 { width: cw.0, height: cw.1 }),
            pos: Some(real_pos),
        };
        if sync.last_client_size != cw || sync.last_pos != real_pos || sync.last_tray_enabled != engine.tray_state().map(|t| t.enabled).unwrap_or(false) {
            engine.set_window_host_state(0, hs.clone());
            sync.last_client_size = cw;
            sync.last_pos = real_pos;
        } else {
            hs.client_size = None;
            hs.pos = None;
            engine.set_window_host_state(0, hs);
        }

        if real_max && !ws.maximized {
            engine.set_window_host_state(0, yu_gfx::WindowHostState { maximized: Some(true), ..Default::default() });
        } else if !real_max && ws.maximized {
            engine.set_window_host_state(0, yu_gfx::WindowHostState { maximized: Some(false), ..Default::default() });
        }
    }

    let camouflage_active = engine
        .gfx_state()
        .is_some_and(|g| g.layer(&yu_gfx::LayerId::new(b":/W0/CAMOUFLAGE")).is_some());
    if camouflage_active {
        let cap = engine
            .last_frame()
            .and_then(|f| f.windows.iter().find(|w| w.number == 0))
            .map(|w| decode_script_text(&w.caption, engine.text_tunnel().as_ref()))
            .unwrap_or_default();
        if !cap.is_empty() && window.window_title() != cap {
            window.set_title(&cap);
        }
        sync.last_caption = cap;
    } else if window.window_title() != WINDOW_TITLE {
        window.set_title(WINDOW_TITLE);
        sync.last_caption = WINDOW_TITLE.to_string();
    }

    let tray = engine.tray_state().unwrap_or_default();
    if tray.enabled {
        let icon_key = tray.icon_id.clone();
        let need_new_icon = match (&sync.tray_icon_cache, !icon_key.is_empty()) {
            (None, _) => true,
            (Some((cached_key, _)), true) => *cached_key != icon_key,
            _ => false,
        };
        let new_hicon = if need_new_icon {
            let h = load_tray_hicon(engine, &icon_key);
            if !h.is_null() {
                if let Some((_, old)) = sync.tray_icon_cache.take() {
                    unsafe { DestroyIcon(old); }
                }
                sync.tray_icon_cache = Some((icon_key.clone(), h));
                Some(h)
            } else {
                None
            }
        } else {
            None
        };
        let tip_bytes = if tray.name.is_empty() { WINDOW_TITLE.as_bytes() } else { tray.name.as_slice() };
        window.tray.sync(true, tip_bytes, new_hicon);
    } else if sync.last_tray_enabled {
        window.tray.remove_icon();
    }
    sync.last_tray_enabled = tray.enabled;

    for (menu_id, _context) in engine.take_menu_popup_requests() {
        let root = menu_id.unwrap_or_else(|| tray.menu_id.clone());
        show_engine_menu(window, engine, &root);
    }
}

thread_local! {
    static INPUT_RELEASE_HOOK: std::cell::RefCell<Option<*mut HostInputState>> = const { std::cell::RefCell::new(None) };
}

fn show_engine_menu(window: &mut WinWindow, engine: &mut Engine, root_id: &[u8]) {
    let root = if root_id.is_empty() { b"MIN/".to_vec() } else { root_id.to_vec() };
    let items = engine.menu_items_for(&root);
    if items.is_empty() {
        return;
    }
    if let Some(res) = window.tray.show_menu(&items, &|id| engine.menu_items_for(id)) {
        if let Some(code) = res.command {
            log::info!("menu selected code={code}");
            engine.set_menu_code(code);
        }
    }
}

fn restore_from_tray_direct(engine: &mut Engine) {
    match engine.call_task_at_label("es.IDSubTask", b"es.WindowMinimumTasktray2") {
        Ok(true) => {
            log::info!("tray icon activated: invoked es.WindowMinimumTasktray2");
            engine.set_window_host_state(0, yu_gfx::WindowHostState { minimized: Some(false), ..Default::default() });
        }
        Ok(false) => {
            engine.set_menu_code(1001);
        }
        Err(e) => {
            log::warn!("call es.WindowMinimumTasktray2 failed: {e}; fallback to menu code 1001");
            engine.set_menu_code(1001);
        }
    }
}

fn handle_tray_events(
    events: Vec<TrayEventKind>,
    window: &mut WinWindow,
    engine: &mut Engine,
) {
    for ev in events {
        match ev {
            TrayEventKind::LeftDown => {
                window.focus_window();
            }
            TrayEventKind::LeftUp => {}
            TrayEventKind::DoubleClick | TrayEventKind::ContextMenu => {
                window.focus_window();
                let root = engine
                    .tray_state()
                    .map(|t| t.menu_id)
                    .filter(|m| !m.is_empty())
                    .unwrap_or_else(|| b"MIN/".to_vec());
                show_engine_menu(window, engine, &root);
            }
        }
    }
}

fn load_tray_hicon(engine: &Engine, icon_layer_id: &[u8]) -> HICON {
    let mut path_candidates: Vec<String> = Vec::new();
    if icon_layer_id == b"ICONCG" || icon_layer_id.is_empty() {
        path_candidates.push("cgsys/trayicon".to_string());
    }
    if !icon_layer_id.is_empty() {
        if let Ok(s) = Codec::Cp932.decode(icon_layer_id, b"tray-icon") {
            let s = s.trim_start_matches(':').trim_start_matches("/W0/").to_string();
            if !s.is_empty() && s.is_ascii() {
                path_candidates.push(s);
            }
        }
    }
    if let Some(state) = engine.gfx_state() {
        if let Some(layer) = state.layer(&yu_gfx::LayerId::new(icon_layer_id)) {
            if let yu_gfx::TextureRef::Asset(key) = &layer.texture {
                if let Ok(s) = Codec::Cp932.decode(key, b"tray-key") {
                    path_candidates.insert(0, s);
                }
            }
        }
    }
    path_candidates.push("cgsys/trayicon".to_string());

    if let Ok(source) = engine.project().open_source() {
        for base in path_candidates {
            for candidate in [base.clone(), format!("{base}.png")] {
                let norm = candidate.replace('/', "\\");
                if let Ok(key) = yu_vfs::LookupKey::new(norm.as_bytes(), Codec::Cp932) {
                    if let Ok(bytes) = source.open(&key) {
                        if let Ok(tex) = yu_render::core::texture::decode_asset(&bytes, yu_render::core::RenderTuning::default()) {
                            let h = icon_from_rgba(tex.width, tex.height, &tex.rgba);
                            if !h.is_null() {
                                return h;
                            }
                        }
                    }
                }
            }
        }
    }
    std::ptr::null_mut()
}

fn decode_script_text(bytes: &[u8], tunnel: Option<&yu_format::text::TunnelTable>) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    if let Some(t) = tunnel {
        let (chars, _) = yu_format::text::TextCodec::with_tunnel(Codec::Cp932, t).decode_lossy(bytes);
        return chars.into_iter().collect();
    }
    Codec::Cp932.decode(bytes, b"script-text").unwrap_or_else(|_| String::from_utf8_lossy(bytes).into_owned())
}

fn handle_engine_dialogs(
    window: &WinWindow,
    engine: &mut Engine,
) {
    if engine.pending_dialogs().is_empty() {
        return;
    }
    let tunnel = engine.text_tunnel();
    while let Some(request) = engine.pending_dialogs().first().cloned() {
        if std::env::var_os("EUPHORIA_AUTO_OK_DIALOGS").is_some() {
            let text = decode_script_text(&request.text, tunnel.as_ref());
            log::warn!("auto-answering dialog id={} text={text:?}", request.id);
            let button = request.default_button.clamp(1, request.buttons.count());
            let text_bytes = request.requires_text().then_some(b"player" as &[u8]);
            let _ = engine.answer_dialog(request.id, button, text_bytes);
            continue;
        }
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

fn is_software_adapter(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("warp") || n.contains("basic render") || n.contains("llvmpipe") || n.contains("swiftshader") || n.contains("software")
}

fn pick_hardware_backend_order() -> Vec<wgpu::Backends> {
    let mut software_fallback: Vec<wgpu::Backends> = Vec::new();
    for backends in [wgpu::Backends::DX12, wgpu::Backends::VULKAN] {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = backends;
        let instance = wgpu::Instance::new(desc);
        let adapters = pollster::block_on(instance.enumerate_adapters(backends));
        let infos: Vec<_> = adapters.iter().map(|a| a.get_info()).collect();
        for info in &infos {
            log::info!("wgpu candidate adapter: {} backend={:?} type={:?}", info.name, info.backend, info.device_type);
        }
        if infos.iter().any(|i| !is_software_adapter(&i.name)) {
            return vec![backends];
        }
        if !infos.is_empty() {
            software_fallback.push(backends);
        }
    }
    software_fallback.extend([wgpu::Backends::DX12, wgpu::Backends::VULKAN]);
    software_fallback.dedup();
    software_fallback
}

fn stage_dxil_cache(dirs: &HostDirs, ctx: &GpuContext) -> Option<std::path::PathBuf> {
    if ctx.backend != wgpu::Backend::Dx12 || !ctx.device.features().contains(wgpu::Features::PASSTHROUGH_SHADERS) {
        return None;
    }
    let dir = dirs.support_dir.join("dxil");
    let stamp_path = dir.join(".stamp");
    if fs::read_to_string(&stamp_path).ok().as_deref() == Some(DXIL_STAMP)
        && DXIL_FILES.iter().all(|(rel, _)| dir.join(rel).is_file())
    {
        return Some(dir);
    }
    fs::create_dir_all(&dir).ok()?;
    for (rel, z) in DXIL_FILES {
        let bytes = decompress_z(z).ok()?;
        fs::write(dir.join(rel), bytes).ok()?;
    }
    fs::write(&stamp_path, DXIL_STAMP).ok()?;
    log::info!("staged {} precompiled DXIL files to {}", DXIL_FILES.len(), dir.display());
    Some(dir)
}

fn create_gpu_context() -> Result<GpuContext, String> {
    if let Ok(env_b) = std::env::var("EUPHORIA_WGPU_BACKEND") {
        let b = match env_b.to_ascii_lowercase().as_str() {
            "dx12" => wgpu::Backends::DX12,
            "vulkan" => wgpu::Backends::VULKAN,
            "gl" => wgpu::Backends::GL,
            _ => wgpu::Backends::PRIMARY,
        };
        let ctx = GpuContext::new(&DeviceOptions { backends: Some(b), ..DeviceOptions::default() })
            .map_err(|e| format!("wgpu {b:?} init failed: {e}"))?;
        return Ok(ctx);
    }
    let mut candidates = pick_hardware_backend_order();
    candidates.push(wgpu::Backends::GL);
    let mut last_err = String::new();
    for backends in candidates {
        match GpuContext::new(&DeviceOptions {
            backends: Some(backends),
            ..DeviceOptions::default()
        }) {
            Ok(ctx) => return Ok(ctx),
            Err(e) => last_err = format!("backends={backends:?}: {e}"),
        }
    }
    Err(format!("wgpu adapter/device init failed: {last_err}"))
}

struct HostInputState {
    quit: bool,
    cursor: (i64, i64),
    last_sent_cursor: Option<(i64, i64)>,
    mouse_moved: bool,
    key_states: BTreeMap<String, bool>,
    pulses: VecDeque<String>,
    tray_events: Vec<TrayEventKind>,
}

impl Default for HostInputState {
    fn default() -> Self {
        Self {
            quit: false,
            cursor: (512, 384),
            last_sent_cursor: None,
            mouse_moved: false,
            key_states: BTreeMap::new(),
            pulses: VecDeque::new(),
            tray_events: Vec::new(),
        }
    }
}

impl HostInputState {
    fn set_cursor(&mut self, pos: (i64, i64)) {
        if self.cursor != pos {
            self.cursor = pos;
            self.mouse_moved = true;
        }
    }

    fn drain_tray_events(&mut self) -> Vec<TrayEventKind> {
        std::mem::take(&mut self.tray_events)
    }

    fn release_all_held(&mut self, engine: &mut Engine) {
        let names: Vec<String> = self.key_states.keys().cloned().collect();
        for name in names {
            self.key_states.insert(name.clone(), false);
            engine.set_input(&name, false);
        }
        engine.set_input("MOUSE_L", false);
        engine.set_input("MOUSE_R", false);
        engine.set_input("MOUSE_M", false);
        self.last_sent_cursor = None;
    }

    fn reset_held(&mut self, engine: &mut Engine) {
        self.release_all_held(engine);
    }

    fn flush(&mut self, engine: &mut Engine) {
        let keys: Vec<(String, bool)> = self.key_states.iter().map(|(k, v)| (k.clone(), *v)).collect();
        for (name, down) in keys {
            engine.set_input(&name, down);
        }
        for pulse in self.pulses.drain(..) {
            engine.pulse_input(&pulse);
        }
        if self.mouse_moved || self.last_sent_cursor != Some(self.cursor) {
            engine.set_cursor(self.cursor.0, self.cursor.1);
            self.last_sent_cursor = Some(self.cursor);
            self.mouse_moved = false;
        }
    }
}

fn apply_raw_event(event: &RawInputEvent, window: &mut WinWindow, engine: &mut Engine, state: &mut HostInputState) {
    match event {
        RawInputEvent::Quit => {
            state.quit = true;
        }
        RawInputEvent::FocusLost => state.release_all_held(engine),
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
            }
        }
        RawInputEvent::WindowActiveState(_) => {}
        RawInputEvent::HostMenuCommand(id) => {
            engine.set_menu_code(*id);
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
                let prev = state.key_states.get(&name).copied().unwrap_or(false);
                if prev != *down || (*down && !*repeat) {
                    state.key_states.insert(name, *down);
                }
            }
        }
        RawInputEvent::MouseMoved { point } => {
            let (vw, vh) = window.client_size();
            let vp = engine.viewport();
            if let Some(pos) = input::client_point_to_game(
                point.x,
                point.y,
                f64::from(vw),
                f64::from(vh),
                vp.width,
                vp.height,
            ) {
                state.set_cursor(pos);
            }
        }
        RawInputEvent::MouseButton { button, down, point } => {
            let (vw, vh) = window.client_size();
            let vp = engine.viewport();
            if let Some(pos) = input::client_point_to_game(
                point.x,
                point.y,
                f64::from(vw),
                f64::from(vh),
                vp.width,
                vp.height,
            ) {
                state.set_cursor(pos);
            }
            let prev = state.key_states.get(*button).copied().unwrap_or(false);
            if prev != *down {
                state.key_states.insert((*button).to_string(), *down);
            }
        }
        RawInputEvent::Wheel { delta } => {
            let button = if *delta > 0 { "MOUSE_U" } else { "MOUSE_D" };
            let count = (delta.unsigned_abs() as i32 / 120).clamp(1, 6) as usize;
            for _ in 0..count {
                state.pulses.push_back(button.to_string());
            }
        }
        RawInputEvent::ClosePopupMenu => {}
    }
}

pub fn run(options: RunOptions) -> Result<(), String> {
    let dirs = HostDirs::resolve(&options.launch)?;
    fs::create_dir_all(&dirs.support_dir).map_err(|e| format!("create {} failed: {e}", dirs.support_dir.display()))?;
    fs::create_dir_all(&dirs.save_dir).map_err(|e| format!("create {} failed: {e}", dirs.save_dir.display()))?;
    let _ = fs::remove_file(dirs.support_dir.join("error.txt"));
    write_boot(&dirs, "01 directories ready");

    let mut window = WinWindow::create(WINDOW_TITLE, 1024, 768);
    if let Ok(icon_bytes) = decompress_z(ICON_JPG_Z) {
        if let Ok(tex) = yu_render::core::texture::decode_asset(&icon_bytes, yu_render::core::RenderTuning::default()) {
            window.set_app_icon_rgba(&tex.rgba, tex.width, tex.height);
        }
    }
    write_boot(&dirs, "02 Win32 window created (Euphoria HD)");

    let mut ctx = create_gpu_context()?;
    if !DXIL_FILES.is_empty() {
        if let Some(dxil_dir) = stage_dxil_cache(&dirs, &ctx) {
            ctx.dxil_dir = Some(dxil_dir);
        }
    }
    ctx.text_storage = false;
    log::info!("GPU adapter: {} ({:?}, {:?})", ctx.adapter_info.name, ctx.backend, ctx.adapter_info.device_type);
    if is_software_adapter(&ctx.adapter_info.name) {
        log::warn!("using software rasterizer adapter '{}' — startup and rendering will be slow; install GPU drivers or pass EUPHORIA_WGPU_BACKEND=dx12", ctx.adapter_info.name);
    }
    write_boot(&dirs, "03 wgpu device created");

    let (raw_display, raw_window) = window.surface_handles();
    let mut presenter = DxPresenter::new(&ctx, raw_display, raw_window, window.client_size())?;
    write_boot(&dirs, "04 surface configured");

    let mut engine = match build_engine(&dirs, &ctx, &options) {
        Ok(engine) => engine,
        Err(e) => {
            if options.self_test_frames.is_none() {
                window.present_alert(WINDOW_TITLE, &e);
            }
            return Err(e);
        }
    };
    window.set_title(WINDOW_TITLE);
    {
        let normal = decode_png_rgba(POINTER_NORMAL_Z);
        let click = decode_png_rgba(POINTER_CLICK_Z);
        if normal.is_none() || click.is_none() {
            log::warn!("failed to decode embedded pointer cursors (normal={}, click={})", normal.is_some(), click.is_some());
        }
        window.install_builtin_cursors(normal, click);
    }
    if !options.no_audio {
        match WinAudio::new() {
            Ok(audio) => engine.attach_audio(Box::new(audio)),
            Err(e) => log::warn!("audio init failed, continuing without audio output: {e}"),
        }
    }
    write_boot(&dirs, "05 engine ready");
    window.show_initial_window();
    {
        let (w, h) = window.client_size();
        presenter.resize(&ctx.device, w, h);
        window.pump_once();
    }

    if let Some(frames) = options.self_test_frames {
        let res = run_self_test(
            &mut window,
            &ctx,
            &mut presenter,
            &mut engine,
            frames,
            options.screenshot.as_deref(),
        );
        match &res {
            Ok(()) => write_boot(&dirs, "99 self-test clean exit"),
            Err(e) => {
                let _ = fs::write(dirs.support_dir.join("error.txt"), e);
                if let Some(path) = &options.screenshot {
                    let _ = save_screen_target(&ctx, &engine, path);
                }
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

    INPUT_RELEASE_HOOK.with(|h| *h.borrow_mut() = Some(&mut input_state as *mut HostInputState));

    while !input_state.quit {
        handle_engine_dialogs(&window, &mut engine);

        for event in window.poll_events() {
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
        handle_tray_events(tray_events, &mut window, &mut engine);

        input_state.flush(&mut engine);

        let host_min = window.is_minimized();
        let want_bg = engine.background_exec_enabled();
        let foreground = window.is_foreground();
        if sync.background_exec != want_bg {
            sync.background_exec = want_bg;
            engine.set_window_host_state(0, yu_gfx::WindowHostState { active: Some(foreground), ..Default::default() });
        }
        let pause_engine = (host_min || !foreground) && !want_bg;
        if sync.engine_paused && !pause_engine {
            engine.reset_realtime_clock();
        }
        sync.engine_paused = pause_engine;

        if pause_engine {
            std::thread::sleep(Duration::from_millis(20));
            sync_window_with_engine(&mut window, &mut engine, &mut sync);
            continue;
        }

        engine.tick_realtime().map_err(|e| format!("engine tick failed: {e}"))?;
        if window.cursor_in_client() && input_state.last_sent_cursor.is_some_and(|sent| sent != engine.cursor()) {
            let ec = engine.cursor();
            input_state.cursor = ec;
            input_state.last_sent_cursor = Some(ec);
            warp_game_cursor_to_client(&window, ec.0, ec.1, engine.viewport().width, engine.viewport().height);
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
            log::info!("engine reached terminal lifecycle: {lifecycle:?}");
            break;
        }

        sync_window_with_engine(&mut window, &mut engine, &mut sync);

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
        let click_state = left_down || hand_hover || kind == 11;
        window.update_cursor(visible, kind, sync.cursor_custom.as_ref(), click_state);

        if !window.is_minimized() {
            let (w, h) = window.client_size();
            presenter.resize(&ctx.device, w, h);
            if let Err(e) = presenter.present(&ctx, &engine) {
                log::warn!("present failed: {e}");
            }
        }

        let now = Instant::now();
        if next_frame > now {
            std::thread::sleep((next_frame - now).min(Duration::from_millis(6)));
        } else {
            std::thread::sleep(Duration::from_millis(1));
        }
        let after = Instant::now();
        next_frame = if next_frame <= after { after + frame_interval } else { next_frame };
    }

    INPUT_RELEASE_HOOK.with(|h| *h.borrow_mut() = None);
    window.force_cursor_visible();
    write_boot(&dirs, "99 clean exit");
    Ok(())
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

fn run_scripted_self_test(
    window: &mut WinWindow,
    ctx: &GpuContext,
    presenter: &mut DxPresenter,
    engine: &mut Engine,
    plan: &str,
) -> Result<(), String> {
    let mut events: Vec<(u32, String, bool)> = Vec::new();
    let mut actions: Vec<(u32, String, String)> = Vec::new();
    let mut shots: Vec<(u32, String)> = Vec::new();
    let mut max_f = 0u32;
    for step in plan.split(';') {
        if step.trim().is_empty() {
            continue;
        }
        if let Some(rest) = step.strip_prefix("shot@") {
            let (f, path) = rest.split_once(':').ok_or("bad shot spec")?;
            let frame = f.parse::<u32>().map_err(|_| "bad shot frame")?;
            shots.push((frame, path.to_string()));
            max_f = max_f.max(frame);
        } else if let Some(rest) = step.strip_prefix("cursor@") {
            let (f, xy) = rest.split_once(':').ok_or("bad cursor spec")?;
            let (xs, ys) = xy.split_once(',').ok_or("bad cursor xy")?;
            let frame = f.parse::<u32>().map_err(|_| "bad cursor frame")?;
            let x: i64 = xs.parse().map_err(|_| "bad cursor x")?;
            let y: i64 = ys.parse().map_err(|_| "bad cursor y")?;
            events.push((frame, format!("__CURSOR__{x},{y}"), true));
        } else if let Some(rest) = step.strip_prefix("do@") {
            let (f, spec) = rest.split_once(':').ok_or("bad action spec")?;
            let frame = f.parse::<u32>().map_err(|_| "bad action frame")?;
            let (op, arg) = spec.split_once('=').unwrap_or((spec, ""));
            actions.push((frame, op.to_string(), arg.to_string()));
            max_f = max_f.max(frame + 1);
        } else {
            let (range, key) = step.split_once(':').ok_or("bad key step")?;
            let (s, e) = range.split_once('-').ok_or("bad range")?;
            let start = s.parse::<u32>().map_err(|_| "bad start")?;
            let end = e.parse::<u32>().map_err(|_| "bad end")?;
            events.push((start, key.to_string(), true));
            events.push((end, key.to_string(), false));
            max_f = max_f.max(end);
        }
    }
    let total = max_f + 30;
    let mut sync = WindowSync::default();
    for i in 0..=total {
        handle_engine_dialogs(window, engine);
        window.pump_once();
        for (frame, key, down) in &events {
            if i == *frame {
                if let Some(coords) = key.strip_prefix("__CURSOR__") {
                    if let Some((xs, ys)) = coords.split_once(',') {
                        engine.set_cursor(xs.parse().unwrap_or(0), ys.parse().unwrap_or(0));
                    }
                } else {
                    engine.set_input(key, *down);
                }
            }
        }
        for (frame, op, arg) in &actions {
            if i == *frame {
                match op.as_str() {
                    "winmin" => engine.request_window_minimize(),
                    "winclose" => engine.request_window_close(),
                    "menucmd" => {
                        let code: i64 = arg.parse().unwrap_or(0);
                        engine.set_menu_code(code);
                    }
                    "trayclick" => restore_from_tray_direct(engine),
                    "traymenu" => {
                        let root = engine
                            .tray_state()
                            .map(|t| t.menu_id)
                            .filter(|m| !m.is_empty())
                            .unwrap_or_else(|| b"MIN/".to_vec());
                        let items = engine.menu_items_for(&root);
                        println!("SELFTEST tray_menu_items={}", items.len());
                    }
                    "focuslose" => window.focus_window(),
                    "setfocus" => window.focus_window(),
                    "maximize" => window.set_maximized(true),
                    "unmaximize" => window.set_maximized(false),
                    _ => {}
                }
                println!("SELFTEST action frame={i} op={op} arg={arg}");
            }
        }
        engine.tick().map_err(|e| format!("scripted tick {i} failed: {e}"))?;
        sync_window_with_engine(window, engine, &mut sync);
        let hand = yu_host::cursor::pointer_hand(engine.input_settings(), engine.last_frame(), engine.cursor());
        window.update_cursor(true, 0, None, hand);
        if i % 10 == 0 {
            let tray = engine.tray_state().unwrap_or_default();
            println!(
                "SELFTEST state f={i} title={:?} min={} max={} fs={} tray={} menu_n={} dialogs={} tunnel={}",
                window.window_title(),
                window.is_minimized(),
                window.is_maximized(),
                window.fullscreen_flag(),
                tray.enabled,
                engine.menu_items_for(b"MIN/").len(),
                engine.pending_dialogs().len(),
                engine.text_tunnel().map(|t| t.len()).unwrap_or(0),
            );
        }
        if i % 5 == 0 || shots.iter().any(|(f, _)| *f == i) {
            let (w, h) = window.client_size();
            presenter.resize(&ctx.device, w, h);
            if !window.is_minimized() {
                presenter.present(ctx, engine)?;
            }
        }
        for (f, path) in &shots {
            if *f == i {
                save_screen_target(ctx, engine, Path::new(path))?;
                println!("scripted shot at frame {i}: {path}");
            }
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    println!("SELFTEST script_errors={:?}", engine.script_errors());
    Ok(())
}

fn write_boot(dirs: &HostDirs, stage: &str) {
    let _ = fs::create_dir_all(&dirs.support_dir);
    let _ = fs::write(dirs.support_dir.join("boot.txt"), format!("{stage}\n"));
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

fn run_self_test(
    window: &mut WinWindow,
    ctx: &GpuContext,
    presenter: &mut DxPresenter,
    engine: &mut Engine,
    frames: u32,
    screenshot: Option<&Path>,
) -> Result<(), String> {
    if let Ok(plan) = std::env::var("EUPHORIA_SELF_TEST_PLAN") {
        return run_scripted_self_test(window, ctx, presenter, engine, &plan);
    }
    let total = if screenshot.is_some() { frames.saturating_add(600).max(600) } else { frames };
    let mut sync = WindowSync::default();
    for i in 0..total {
        handle_engine_dialogs(window, engine);
        window.pump_once();
        engine.tick().map_err(|e| format!("self-test tick {i} failed: {e}"))?;
        sync_window_with_engine(window, engine, &mut sync);
        if i % 5 == 0 || i + 1 == total {
            let (w, h) = window.client_size();
            presenter.resize(&ctx.device, w, h);
            presenter.present(ctx, engine)?;
        }
        if screenshot.is_some() && i + 1 == total {
            if let Some(path) = screenshot {
                save_screen_target(ctx, engine, path)?;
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
