use std::time::Instant;

use yu_render::core::TextureStore;
#[cfg(feature = "wgpu-backend")]
use yu_render::driver::FrameRenderer;
#[cfg(feature = "wgpu-backend")]
use yu_render::wgpu::WgpuRenderer;

use crate::CliResult;
use crate::Failure;
use crate::engine::EngineOptions;
use crate::engine::FontChoice;
use crate::project::Project;

pub(crate) type CustomRendererFactory = Box<dyn FnOnce(TextureStore) -> Box<dyn FrameRenderer>>;

pub(crate) struct RendererInitAssets<'a> {
    pub boot_ms: f64,
    pub boot_started: Instant,
    pub probe_order: Vec<yu_gfx::ImageFormat>,
    pub mount: std::sync::Arc<yu_vfs::Mount>,
    pub state: &'a std::rc::Rc<std::cell::RefCell<yu_gfx::GfxState>>,
    pub capture_bridge: &'a mut Option<crate::capture::SharedCapture>,
    pub tunnel: &'a Option<yu_format::text::TunnelTable>,
}

pub(crate) fn init_renderer_and_fonts(
    _project: &Project,
    opts: &EngineOptions,
    params: RendererInitAssets<'_>,
    custom: Option<CustomRendererFactory>,
) -> CliResult<Box<dyn FrameRenderer>> {
    let RendererInitAssets {
        boot_ms,
        boot_started,
        probe_order,
        mount,
        state,
        capture_bridge,
        tunnel,
    } = params;
    let renderer_started = Instant::now();
    let mut store = TextureStore::new_with_tuning(Box::new(mount), probe_order, opts.tuning);
    store.set_resident_assets(state.borrow().resident_assets());
    let mut renderer: Box<dyn FrameRenderer> = if let Some(make) = custom {
        make(store)
    } else {
        #[cfg(feature = "wgpu-backend")]
        {
            let context = opts
                .gpu_context
                .clone()
                .ok_or_else(|| Failure::runtime("wgpu backend requires gpu_context"))?;
            let wgpu = WgpuRenderer::new_with_context_and_tuning(store, context, opts.tuning)
                .map_err(|d| Failure::runtime(format!("wgpu init failed: {d}")))?;
            Box::new(wgpu)
        }
        #[cfg(not(feature = "wgpu-backend"))]
        {
            return Err(Failure::runtime("wgpu-backend feature is disabled"));
        }
    };
    if let Some(bridge) = capture_bridge.as_mut() {
        if let Some(source) = renderer.snapshot_source() {
            bridge.set_source(source);
            bridge.set_eager(false);
        } else {
            bridge.set_eager(true);
        }
    }
    if tunnel.is_some() {
        renderer.set_text_tunnel(tunnel.clone());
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
            renderer.set_default_font(Some(family.clone()));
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
            renderer.set_default_font(Some(family.clone()));
            log::info!(
                target : "yu-font",
                "[font] host default from font_bytes[{index}] -> family \"{family}\""
            );
        }
    }
    {
        let families = renderer.font_families();
        let default_name = if opts.host_fonts_only {
            renderer.host_default_cp932().or_else(|| families.first().cloned())
        } else {
            renderer.host_default_cp932()
        };
        let mut engine_families = if opts.host_fonts_only {
            Vec::new()
        } else {
            renderer.engine_default_names_cp932()
        };
        if !opts.host_fonts_only {
            for name in yu_font::ENGINE_DEFAULT_FAMILIES.iter().copied().chain([
                "MS Gothic",
                "MS PGothic",
                "MS Mincho",
                "MS PMincho",
            ]) {
                if let Ok(bytes) = yu_format::codec::encode(name, b"fontlist")
                    && !bytes.is_empty()
                    && !engine_families.contains(&bytes)
                {
                    engine_families.push(bytes);
                }
            }
            log::info!(
                target : "yu-font", "[font] host font list for FONTINFO: {} entries ({})",
                families.len(), "in-game selector enabled"
            );
        }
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
