use std::sync::Arc;

use yu_gfx::CompositorFrame;
use yu_render::core::RenderReport;
use yu_render::core::Surface;
use yu_render::soft::SoftRenderer;
use yu_render::wgpu::WgpuRenderer;

use crate::Failure;

type RenderedFrame = (Arc<Surface>, Arc<RenderReport>, Option<(u64, u32, u32)>);
pub(crate) enum Renderer {
    Soft(Box<SoftRenderer>),
    Wgpu(Box<WgpuRenderer>),
}

impl Renderer {
    pub(crate) fn text_composer(&mut self) -> &mut yu_render::core::TextComposer {
        match self {
            Renderer::Soft(renderer) => renderer.text_composer(),
            Renderer::Wgpu(renderer) => renderer.text_composer(),
        }
    }

    pub(crate) fn backend_name(&self) -> &'static str {
        match self {
            Renderer::Soft(_) => "soft",
            Renderer::Wgpu(_) => "wgpu",
        }
    }

    pub(crate) fn is_wgpu(&self) -> bool {
        matches!(self, Renderer::Wgpu(_))
    }

    pub(crate) fn reset(&mut self) {
        match self {
            Renderer::Soft(renderer) => renderer.reset(),
            Renderer::Wgpu(renderer) => renderer.reset(),
        }
    }

    pub(crate) fn preload_assets(&mut self, keys: &[Vec<u8>]) -> (u64, u64) {
        match self {
            Renderer::Soft(renderer) => renderer.preload_assets(keys),
            Renderer::Wgpu(renderer) => renderer.preload_assets(keys),
        }
    }

    pub(crate) fn asset_cached(&self, key: &[u8]) -> bool {
        match self {
            Renderer::Soft(renderer) => renderer.asset_cached(key),
            Renderer::Wgpu(renderer) => renderer.asset_cached(key),
        }
    }

    pub(crate) fn prefetch_assets(&mut self, keys: &[Vec<u8>]) -> u64 {
        match self {
            Renderer::Soft(renderer) => renderer.prefetch_assets(keys),
            Renderer::Wgpu(renderer) => renderer.prefetch_assets(keys),
        }
    }

    pub(crate) fn extend_warm_uploads(&mut self, keys: &[Vec<u8>]) {
        if let Renderer::Wgpu(renderer) = self {
            renderer.extend_warm_uploads(keys);
        }
    }

    pub(crate) fn prefetch_enabled(&self) -> bool {
        match self {
            Renderer::Soft(renderer) => renderer.prefetch_enabled(),
            Renderer::Wgpu(renderer) => renderer.prefetch_enabled(),
        }
    }

    pub(crate) fn set_host_fonts_only(&mut self, only: bool) {
        self.text_composer().set_host_fonts_only(only);
    }

    pub(crate) fn add_font_bytes(&mut self, bytes: &[std::sync::Arc<Vec<u8>>]) {
        self.text_composer().add_font_bytes(bytes);
    }

    pub(crate) fn warm_text(&mut self) {
        match self {
            Renderer::Soft(renderer) => renderer.warm_text(),
            Renderer::Wgpu(renderer) => renderer.warm_text(),
        }
    }

    #[must_use]
    pub(crate) fn font_summary(&self) -> Option<&str> {
        match self {
            Renderer::Soft(renderer) => renderer.font_summary(),
            Renderer::Wgpu(renderer) => renderer.font_summary(),
        }
    }

    #[must_use]
    pub(crate) fn glyph_cache_stats(&self) -> Option<yu_font::CacheStats> {
        match self {
            Renderer::Soft(renderer) => renderer.glyph_cache_stats(),
            Renderer::Wgpu(renderer) => renderer.glyph_cache_stats(),
        }
    }

    pub(crate) fn set_force_font(&mut self, family: Option<String>) {
        self.text_composer().set_force_font(family);
    }

    pub(crate) fn set_default_font(&mut self, family: Option<String>) {
        self.text_composer().set_default_font(family);
    }

    pub(crate) fn host_default_cp932(&mut self) -> Option<Vec<u8>> {
        self.text_composer().host_default_cp932()
    }

    pub(crate) fn engine_default_names_cp932(&mut self) -> Vec<Vec<u8>> {
        self.text_composer().engine_default_names_cp932()
    }

    pub(crate) fn set_text_tunnel(&mut self, tunnel: Option<yu_format::text::TunnelTable>) {
        self.text_composer().set_tunnel(tunnel);
    }

    pub(crate) fn set_text_transform(&mut self, transform: std::sync::Arc<yu_format::text::TextTransform>) {
        self.text_composer().set_transform(Some(transform));
    }

    pub(crate) fn textures_mut(&mut self) -> &mut yu_render::core::TextureStore {
        match self {
            Renderer::Soft(renderer) => renderer.textures_mut(),
            Renderer::Wgpu(renderer) => renderer.textures_mut(),
        }
    }

    pub(crate) fn font_families(&mut self) -> Vec<Vec<u8>> {
        self.text_composer().catalog_cp932()
    }

    pub(crate) fn render(&mut self, frame: &CompositorFrame) -> Result<RenderedFrame, Failure> {
        match self {
            Renderer::Soft(renderer) => {
                let out = renderer.render_frame(frame);
                Ok((out.surface, Arc::new(out.report), None))
            }
            Renderer::Wgpu(renderer) => {
                let streaming = renderer
                    .render_frame_streaming(frame)
                    .map_err(|d| Failure::runtime(format!("wgpu render failed: {d}")))?;
                let screen = Some((streaming.screen_id, streaming.screen_width, streaming.screen_height));
                Ok((streaming.surface, Arc::new(streaming.report), screen))
            }
        }
    }
}
