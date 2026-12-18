use super::*;

pub(crate) enum Renderer {
    Soft(SoftRenderer),
    Wgpu {
        renderer: Box<WgpuRenderer>,

        check: Option<SoftRenderer>,

        configured: bool,
    },
}

impl Renderer {
    pub(crate) fn text_composer(&mut self) -> &mut yu_render::core::TextComposer {
        match self {
            Renderer::Soft(renderer) => renderer.text_composer(),
            Renderer::Wgpu { renderer, .. } => renderer.text_composer(),
        }
    }

    pub(crate) fn backend_name(&self) -> &'static str {
        match self {
            Renderer::Soft(_) => "soft",
            Renderer::Wgpu { .. } => "wgpu",
        }
    }

    pub(crate) fn is_wgpu(&self) -> bool {
        match self {
            Renderer::Soft(_) => false,
            Renderer::Wgpu { .. } => true,
        }
    }

    pub(crate) fn reset(&mut self) {
        match self {
            Renderer::Soft(renderer) => renderer.reset(),
            Renderer::Wgpu {
                renderer, check, ..
            } => {
                renderer.reset();
                if let Some(soft) = check.as_mut() {
                    soft.reset();
                }
            }
        }
    }

    pub(crate) fn preload_assets(&mut self, keys: &[Vec<u8>]) -> (u64, u64) {
        match self {
            Renderer::Soft(renderer) => renderer.preload_assets(keys),
            Renderer::Wgpu { renderer, .. } => renderer.preload_assets(keys),
        }
    }

    pub(crate) fn asset_cached(&self, key: &[u8]) -> bool {
        match self {
            Renderer::Soft(renderer) => renderer.asset_cached(key),
            Renderer::Wgpu { renderer, .. } => renderer.asset_cached(key),
        }
    }

    pub(crate) fn prefetch_assets(&mut self, keys: &[Vec<u8>]) -> u64 {
        match self {
            Renderer::Soft(renderer) => renderer.prefetch_assets(keys),
            Renderer::Wgpu { renderer, .. } => renderer.prefetch_assets(keys),
        }
    }

    pub(crate) fn prefetch_enabled(&self) -> bool {
        match self {
            Renderer::Soft(renderer) => renderer.prefetch_enabled(),
            Renderer::Wgpu { renderer, .. } => renderer.prefetch_enabled(),
        }
    }

    pub(crate) fn add_font_bytes(&mut self, bytes: &[Vec<u8>]) {
        match self {
            Renderer::Soft(renderer) => renderer.text_composer().add_font_bytes(bytes),
            Renderer::Wgpu {
                renderer, check, ..
            } => {
                renderer.text_composer().add_font_bytes(bytes);
                if let Some(soft) = check.as_mut() {
                    soft.text_composer().add_font_bytes(bytes);
                }
            }
        }
    }

    pub fn warm_text(&mut self) {
        match self {
            Renderer::Soft(renderer) => renderer.warm_text(),
            Renderer::Wgpu {
                renderer, check, ..
            } => {
                renderer.warm_text();
                if let Some(soft) = check.as_mut() {
                    soft.warm_text();
                }
            }
        }
    }

    #[must_use]
    pub fn font_summary(&self) -> Option<&str> {
        match self {
            Renderer::Soft(renderer) => renderer.font_summary(),
            Renderer::Wgpu { renderer, .. } => renderer.font_summary(),
        }
    }

    #[must_use]
    pub fn glyph_cache_stats(&self) -> Option<yu_font::CacheStats> {
        match self {
            Renderer::Soft(renderer) => renderer.glyph_cache_stats(),
            Renderer::Wgpu {
                renderer, check, ..
            } => renderer
                .glyph_cache_stats()
                .or_else(|| check.as_ref().and_then(|soft| soft.glyph_cache_stats())),
        }
    }

    pub(crate) fn force_font(&self) -> Option<&str> {
        match self {
            Renderer::Soft(renderer) => renderer.force_font(),
            Renderer::Wgpu { renderer, .. } => renderer.force_font(),
        }
    }

    pub(crate) fn set_force_font(&mut self, family: Option<String>) {
        match self {
            Renderer::Soft(renderer) => renderer.set_force_font(family),
            Renderer::Wgpu { renderer, .. } => renderer.set_force_font(family),
        }
    }

    pub(crate) fn set_default_font(&mut self, family: Option<String>) {
        match self {
            Renderer::Soft(renderer) => renderer.text_composer().set_default_font(family),
            Renderer::Wgpu {
                renderer, check, ..
            } => {
                renderer.text_composer().set_default_font(family.clone());
                if let Some(soft) = check.as_mut() {
                    soft.text_composer().set_default_font(family);
                }
            }
        }
    }

    pub(crate) fn host_default_cp932(&mut self) -> Option<Vec<u8>> {
        match self {
            Renderer::Soft(renderer) => renderer.text_composer().host_default_cp932(),
            Renderer::Wgpu { renderer, .. } => renderer.text_composer().host_default_cp932(),
        }
    }

    pub(crate) fn engine_default_names_cp932(&mut self) -> Vec<Vec<u8>> {
        match self {
            Renderer::Soft(renderer) => renderer.text_composer().engine_default_names_cp932(),
            Renderer::Wgpu { renderer, .. } => {
                renderer.text_composer().engine_default_names_cp932()
            }
        }
    }

    pub(crate) fn set_text_tunnel(&mut self, tunnel: Option<yu_format::text::TunnelTable>) {
        match self {
            Renderer::Soft(renderer) => renderer.text_composer().set_tunnel(tunnel),
            Renderer::Wgpu {
                renderer, check, ..
            } => {
                renderer.text_composer().set_tunnel(tunnel.clone());
                if let Some(soft) = check.as_mut() {
                    soft.text_composer().set_tunnel(tunnel);
                }
            }
        }
    }

    pub(crate) fn set_text_transform(
        &mut self,
        transform: std::sync::Arc<yu_format::text::TextTransform>,
    ) {
        match self {
            Renderer::Soft(renderer) => renderer.text_composer().set_transform(Some(transform)),
            Renderer::Wgpu {
                renderer, check, ..
            } => {
                renderer
                    .text_composer()
                    .set_transform(Some(transform.clone()));
                if let Some(soft) = check.as_mut() {
                    soft.text_composer().set_transform(Some(transform));
                }
            }
        }
    }

    pub(crate) fn textures_mut(&mut self) -> &mut TextureStore {
        match self {
            Renderer::Soft(renderer) => renderer.textures_mut(),
            Renderer::Wgpu { renderer, .. } => renderer.textures_mut(),
        }
    }

    pub(crate) fn font_families(&mut self) -> Vec<Vec<u8>> {
        match self {
            Renderer::Soft(renderer) => renderer.text_composer().catalog_cp932(),
            Renderer::Wgpu { renderer, .. } => renderer.text_composer().catalog_cp932(),
        }
    }

    pub(crate) fn render(
        &mut self,
        frame: &CompositorFrame,
    ) -> Result<(Arc<Surface>, Arc<RenderReport>, Option<(u64, u32, u32)>), Failure> {
        match self {
            Renderer::Soft(renderer) => {
                let out = renderer.render_frame(frame);
                Ok((out.surface, Arc::new(out.report), None))
            }
            Renderer::Wgpu {
                renderer, check, ..
            } => {
                if check.is_none() {
                    let streaming = renderer
                        .render_frame_streaming(frame)
                        .map_err(|d| Failure::runtime(format!("wgpu render failed: {d}")))?;
                    let screen = Some((
                        streaming.screen_id,
                        streaming.screen_width,
                        streaming.screen_height,
                    ));
                    return Ok((streaming.surface, Arc::new(streaming.report), screen));
                }

                let out = renderer
                    .render_frame(frame)
                    .map_err(|d| Failure::runtime(format!("wgpu render failed: {d}")))?;
                if let Some(soft) = check.as_mut() {
                    let soft_out = soft.render_frame(frame);
                    compare_reports(&soft_out.report, &out.report)?;
                    *check = None;
                }
                Ok((out.surface, Arc::new(out.report), None))
            }
        }
    }
}
