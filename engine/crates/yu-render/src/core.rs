pub mod cache;
pub mod png;

#[cfg(any(target_os = "android", target_os = "horizon"))]
pub mod png_libpng;
pub mod report;
pub mod scale;
pub mod surface;
pub mod text;
pub mod texture;
pub mod tuning;

pub use cache::{ImageCacheKey, ImageOpSig, ImageSource, SizeKey, SizeSource};
pub use report::{RenderPhases, RenderReport, SkippedOp};
pub use scale::{
    scale_region, scale_region_display, scale_region_hundredths, scale_region_with_profile,
};
pub use surface::{blit, blit_rgba, Surface};
pub use tuning::{PngBackend, RenderTuning};

pub trait SnapshotSource {
    fn read(&mut self, id: yu_gfx::CopyId) -> Option<Surface>;

    fn read_screen(&mut self) -> Option<Surface> {
        None
    }
}
pub use text::{
    content_hash_rgba, text_base_key, texture_content_hash, ComposedLayer, GlyphPlacement,
    TextComposer, TextPaintStats,
};
pub use texture::{AssetIssue, Texture, TextureStore, SOLID_BLACK_PX, SOLID_EMPTY};
