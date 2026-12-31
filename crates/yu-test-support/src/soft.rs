#![forbid(unsafe_code)]

pub mod imagefilters;
pub mod imageop;
pub mod render;
pub mod text;

pub use imagefilters::apply_akarusa;
pub use imagefilters::apply_bitwise;
pub use imagefilters::apply_blur;
pub use imagefilters::apply_diffusion;
pub use imagefilters::apply_merge;
pub use imagefilters::apply_mono;
pub use imagefilters::apply_mosaic;
pub use imagefilters::apply_raster;
pub use imagefilters::apply_rotation;
pub use imagefilters::apply_saido;
pub use imagefilters::apply_sepia;
pub use imagefilters::apply_whirlpool;
pub use imageop::apply_horizontal;
pub use imageop::apply_meido;
pub use imageop::apply_rect_paint;
pub use imageop::apply_resize;
pub use imageop::apply_reverse;
pub use imageop::apply_trim;
pub use imageop::apply_vertical;
pub use imageop::blend_transition;
pub use render::RenderOutput;
pub use render::SoftRenderer;
pub use text::ComposedLayer;
pub use text::TextComposer;
pub use text::TextPaintStats;
pub use text::content_hash_rgba;
pub use text::text_base_key;
pub use text::texture_content_hash;
pub use texture::AssetIssue;
pub use texture::Texture;
pub use texture::TextureStore;
pub use yu_render::core::ImageCacheKey;
pub use yu_render::core::ImageOpSig;
pub use yu_render::core::ImageSource;
pub use yu_render::core::RenderReport;
pub use yu_render::core::SizeKey;
pub use yu_render::core::SizeSource;
pub use yu_render::core::SkippedOp;
pub use yu_render::core::Surface;
pub use yu_render::core::blit;
pub use yu_render::core::frame_has_drawable_output;
pub use yu_render::core::png;
pub use yu_render::core::scale_region;
pub use yu_render::core::scale_region_display;
pub use yu_render::core::texture;

impl yu_render::driver::FrameRenderer for SoftRenderer {
    fn text_composer(&mut self) -> yu_render::driver::TextComposerRef<'_> {
        yu_render::driver::TextComposerRef::Owned(SoftRenderer::text_composer(self))
    }

    fn reset(&mut self) {
        SoftRenderer::reset(self);
    }

    fn preload_assets(&mut self, keys: &[Vec<u8>]) -> (u64, u64) {
        SoftRenderer::preload_assets(self, keys)
    }

    fn asset_cached(&self, key: &[u8]) -> bool {
        SoftRenderer::asset_cached(self, key)
    }

    fn prefetch_assets(&mut self, keys: &[Vec<u8>]) -> u64 {
        SoftRenderer::prefetch_assets(self, keys)
    }

    fn prefetch_enabled(&self) -> bool {
        SoftRenderer::prefetch_enabled(self)
    }

    fn warm_text(&mut self) {
        SoftRenderer::warm_text(self);
    }

    fn textures_mut(&mut self) -> &mut yu_render::core::TextureStore {
        SoftRenderer::textures_mut(self)
    }

    fn render(
        &mut self,
        frame: &yu_gfx::CompositorFrame,
    ) -> Result<yu_render::driver::FrameRenderOutput, yu_diag::Diag> {
        let out = self.render_frame(frame);
        Ok(yu_render::driver::FrameRenderOutput {
            surface: out.surface,
            report: out.report,
        })
    }

    fn read_snapshot(&mut self, id: yu_gfx::CopyId) -> Option<yu_render::core::Surface> {
        self.snapshot_surface_arc(id).map(|arc| (*arc).clone())
    }
}
