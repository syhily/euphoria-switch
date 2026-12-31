pub mod cache;
pub mod drawable;
#[cfg(feature = "backend-wgpu")]
pub mod exact;
pub mod png;
pub mod report;
pub mod scale;
pub mod surface;
#[cfg(feature = "test-support")]
pub mod test_support;
pub mod text;
pub mod texture;
pub mod tuning;

pub use cache::ImageCacheKey;
pub use cache::ImageOpSig;
pub use cache::ImageSource;
pub use cache::SizeKey;
pub use cache::SizeSource;
pub use drawable::frame_has_drawable_output;
#[cfg(feature = "backend-wgpu")]
pub(crate) use report::IntoSkip;
pub use report::RenderPhases;
pub use report::RenderReport;
pub use report::RenderTiming;
pub use report::RenderTransfer;
pub use report::SkippedOp;
pub use report::SurfacePhases;
pub use scale::scale_region;
pub use scale::scale_region_display;
pub use scale::scale_region_hundredths;
pub use scale::scale_region_with_profile;
pub use surface::Surface;
pub use surface::blit;
pub use surface::blit_rgba;
pub use text::ComposedLayer;
pub use text::GlyphPlacement;
pub use text::TextComposer;
pub use text::TextPaintStats;
pub use text::content_hash_rgba;
pub use text::text_base_key;
pub use text::texture_content_hash;
pub use texture::AssetIssue;
pub use texture::SOLID_BLACK_PX;
pub use texture::SOLID_EMPTY;
pub use texture::Texture;
pub use texture::TextureStore;
pub use tuning::RenderTuning;

pub trait SnapshotSource {
    fn read(&mut self, id: yu_gfx::CopyId) -> Option<Surface>;

    fn read_screen(&mut self) -> Option<Surface> {
        None
    }
}
