use std::time::Instant;

use yu_render::core::TextureStore;
#[cfg(feature = "wgpu-backend")]
use yu_render::driver::FrameRenderer;
#[cfg(feature = "wgpu-backend")]
use yu_render::wgpu::WgpuRenderer;

use crate::CliResult;
use crate::Failure;
use crate::engine::EngineOptions;
use crate::project::Project;

pub(crate) type CustomRendererFactory = Box<dyn FnOnce(TextureStore) -> Box<dyn FrameRenderer>>;

pub(crate) struct RendererInitAssets<'a> {
    pub boot_ms: f64,
    pub boot_started: Instant,
    pub probe_order: Vec<yu_gfx::ImageFormat>,
    pub mount: std::sync::Arc<yu_vfs::Mount>,
    pub state: &'a std::rc::Rc<std::cell::RefCell<yu_gfx::GfxState>>,
    pub tunnel: &'a Option<yu_format::text::TunnelTable>,
    pub text: std::rc::Rc<std::cell::RefCell<yu_render::core::TextComposer>>,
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
        tunnel,
        text,
    } = params;
    let renderer_started = Instant::now();
    let mut store = TextureStore::new_with_tuning(Box::new(mount), probe_order, opts.tuning);
    store.set_resident_assets(state.borrow().assets.resident_assets());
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
    let shared_text = renderer.adopt_text_composer(text);
    if renderer.install_surface_sink(state) {
        log::info!(target: "yu-render", "[surface-sink] gpu command sink installed");
    }
    if !shared_text {
        if tunnel.is_some() {
            renderer.set_text_tunnel(tunnel.clone());
        }
        if !opts.font_bytes.is_empty() {
            renderer.add_font_bytes(&opts.font_bytes);
        }
        if let Some(sheet) = &opts.glyph_sheet
            && let Err(error) = renderer.set_glyph_sheet(sheet.clone())
        {
            log::warn!(target: "yu-font", "[glyph-sheet] embedded sheet skipped: {error}");
        }
        renderer.set_default_font(crate::engine::font::default_font_family(opts)?);
    }
    let text_warm_ms = if opts.warm_text {
        let started = Instant::now();
        renderer.warm_text();
        started.elapsed().as_secs_f64() * 1000.0
    } else {
        0.0
    };
    {
        let families = renderer.font_families();
        let default_name = renderer.host_default_cp932().or_else(|| families.first().cloned());
        let mut state = state.borrow_mut();
        state.set_font_families(families.clone());
        state.text.set_font_selection_meta(default_name, Vec::new());
        log::info!(
            target : "yu-font",
            "[font] host font list for FONTINFO: {} entries ({})",
            families.len(),
            String::from_utf8_lossy(&families.join(&b'/'))
        );
    }
    log::info!(
        target : "yu-cli::engine",
        "startup: boot={boot_ms:.1}ms renderer={:.1}ms text_warm={text_warm_ms:.1}ms total={:.1}ms",
        renderer_started.elapsed().as_secs_f64() * 1000.0, boot_started.elapsed()
        .as_secs_f64() * 1000.0
    );
    Ok(renderer)
}
