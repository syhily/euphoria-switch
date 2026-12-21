use std::time::Instant;

use yu_render::core::TextureStore;
use yu_render::soft::SoftRenderer;
use yu_render::wgpu::WgpuRenderer;

use crate::CliResult;
use crate::Failure;
use crate::engine::Backend;
use crate::engine::EngineOptions;
use crate::engine::FontChoice;
use crate::engine::Renderer;
use crate::engine::boot::device_options;
use crate::project::CODEC;
use crate::project::Project;

pub(crate) struct RendererInitAssets<'a> {
    pub boot_ms: f64,
    pub boot_started: Instant,
    pub probe_order: Vec<yu_gfx::ImageFormat>,
    pub state: &'a std::rc::Rc<std::cell::RefCell<yu_gfx::GfxState>>,
    pub capture_bridge: &'a mut Option<crate::capture::SharedCapture>,
    pub display: &'a yu_format::text::DisplayConfig,
}

pub(crate) fn init_renderer_and_fonts(
    project: &Project,
    opts: &EngineOptions,
    params: RendererInitAssets<'_>,
) -> CliResult<Renderer> {
    let RendererInitAssets {
        boot_ms,
        boot_started,
        probe_order,
        state,
        capture_bridge,
        display,
    } = params;
    let renderer_started = Instant::now();
    let mut store = TextureStore::new_with_tuning(Box::new(project.mount()?), CODEC, probe_order.clone(), opts.tuning);
    store.set_resident_assets(state.borrow().resident_assets());
    let mut renderer = match opts.backend {
        Backend::Soft => Renderer::Soft(SoftRenderer::new_with_tuning(store, opts.tuning)),
        Backend::Wgpu => {
            let wgpu = match &opts.gpu_context {
                Some(context) => WgpuRenderer::new_with_context_and_tuning(store, context.clone(), opts.tuning),
                None => {
                    let device = device_options(opts);
                    WgpuRenderer::new_with_options_and_tuning(store, &device, opts.tuning)
                }
            }
            .map_err(|d| {
                Failure::runtime(format!(
                    "wgpu init failed: {d}; try --wgpu-backend/--wgpu-adapter, or switch to --backend soft"
                ))
            })?;
            let check = if opts.reconcile {
                let mut store =
                    TextureStore::new_with_tuning(Box::new(project.mount()?), CODEC, probe_order, opts.tuning);
                store.set_resident_assets(state.borrow().resident_assets());
                Some(SoftRenderer::new_with_tuning(store, opts.tuning))
            } else {
                None
            };
            Renderer::Wgpu {
                renderer: Box::new(wgpu),
                check,
            }
        }
    };
    if let Some(path) = &opts.trace.preload_file
        && let Ok(raw) = std::fs::read(path)
    {
        let keys: Vec<Vec<u8>> = raw
            .split(|b| *b == 0)
            .filter(|path| !path.is_empty())
            .map(<[u8]>::to_vec)
            .collect();
        if !keys.is_empty() {
            let _ = renderer.preload_assets(&keys);
        }
    }
    if let Some(bridge) = capture_bridge.as_mut() {
        match &renderer {
            Renderer::Wgpu { renderer, .. } => {
                bridge.set_source(renderer.snapshot_source());
                bridge.set_eager(false);
            }
            Renderer::Soft(_) => bridge.set_eager(true),
        }
    }
    if display.tunnel.is_some() {
        renderer.set_text_tunnel(display.tunnel.clone());
    }
    if let Some(transform) = display.transform.clone() {
        renderer.set_text_transform(transform);
    }
    if opts.host_fonts_only {
        renderer.set_host_fonts_only(true);
    }
    if !opts.font_bytes.is_empty() {
        renderer.add_font_bytes(&opts.font_bytes);
    }
    let text_warm_ms = if opts.warm_text {
        let started = Instant::now();
        renderer.warm_text();
        started.elapsed().as_secs_f64() * 1000.0
    } else {
        0.0
    };
    match &opts.font {
        FontChoice::Script => {}
        FontChoice::Family(family) => {
            if opts.font_lock {
                renderer.set_force_font(Some(family.clone()));
                log::info!(
                    target : "yu-font",
                    "[font] locked by host: all FONT requests -> family \"{family}\" \
                     (script NAME/NO/BNO and in-game selection ignored)"
                );
            } else {
                renderer.set_default_font(Some(family.clone()));
                log::info!(
                    target : "yu-font",
                    "[font] host default family \"{family}\" \
                     (engine-default/empty names map to it; explicit in-game choice still wins)"
                );
            }
        }
        FontChoice::HostFont(index) => {
            let bytes = opts.font_bytes.get(*index).ok_or_else(|| {
                Failure::runtime(format!(
                    "FontChoice::HostFont({index}) out of range: font_bytes has {} entries",
                    opts.font_bytes.len()
                ))
            })?;
            let family = yu_font::families_from_bytes(bytes).into_iter().next().ok_or_else(|| {
                Failure::runtime(format!(
                    "font_bytes[{index}] has no usable family (fontdb did not recognize it)"
                ))
            })?;
            if opts.font_lock {
                renderer.set_force_font(Some(family.clone()));
                log::info!(
                    target : "yu-font",
                    "[font] locked by host: font_bytes[{index}] -> family \"{family}\""
                );
            } else {
                renderer.set_default_font(Some(family.clone()));
                log::info!(
                    target : "yu-font",
                    "[font] host default from font_bytes[{index}] -> family \"{family}\""
                );
            }
        }
    }
    if opts.host_fonts_only {
        let families = renderer.font_families();
        let default_name = renderer.host_default_cp932().or_else(|| families.first().cloned());
        let engine_families = families.clone();
        let mut state = state.borrow_mut();
        state.set_font_families(families);
        state.set_font_selection_meta(default_name, engine_families);
    } else if let Ok(override_list) = std::env::var("EUPHORIA_FONT_FAMILIES") {
        let families: Vec<Vec<u8>> = override_list
            .split(';')
            .filter(|s| !s.is_empty())
            .filter_map(|s| yu_format::Codec::Cp932.encode(s, b"fontinfo-env").ok())
            .collect();
        let default_name = families.first().cloned();
        let engine_families = families.clone();
        let mut state = state.borrow_mut();
        state.set_font_families(families);
        state.set_font_selection_meta(default_name, engine_families);
    } else {
        let families = renderer.font_families();
        let default_name = renderer.host_default_cp932();
        let mut engine_families = renderer.engine_default_names_cp932();
        for name in yu_font::ENGINE_DEFAULT_FAMILIES {
            let Ok(bytes) = yu_format::Codec::Cp932.encode(name, b"fontlist") else {
                continue;
            };
            if !bytes.is_empty() && !engine_families.contains(&bytes) {
                engine_families.push(bytes);
            }
        }
        for name in ["MS Gothic", "MS PGothic", "MS Mincho", "MS PMincho"] {
            let Ok(bytes) = yu_format::Codec::Cp932.encode(name, b"fontlist") else {
                continue;
            };
            if !bytes.is_empty() && !engine_families.contains(&bytes) {
                engine_families.push(bytes);
            }
        }
        log::info!(
            target : "yu-font", "[font] host font list for FONTINFO: {} entries ({})",
            families.len(), if opts.font_lock { "font lock: in-game selection ignored" }
            else { "in-game selector enabled" }
        );
        let mut state = state.borrow_mut();
        state.set_font_families(families);
        state.set_font_selection_meta(default_name, engine_families);
    }
    log::info!(
        target : "yu-cli::engine",
        "startup: boot={boot_ms:.1}ms renderer={:.1}ms text_warm={text_warm_ms:.1}ms total={:.1}ms",
        renderer_started.elapsed().as_secs_f64() * 1000.0, boot_started.elapsed()
        .as_secs_f64() * 1000.0
    );
    Ok(renderer)
}
