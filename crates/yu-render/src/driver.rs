use std::sync::Arc;

use yu_diag::Diag;
use yu_gfx::CompositorFrame;

use crate::core::RenderReport;
use crate::core::SnapshotSource;
use crate::core::Surface;
use crate::core::TextComposer;
use crate::core::TextureStore;
use crate::wgpu::WgpuRenderer;

#[derive(Debug)]
pub struct FrameRenderOutput {
    pub surface: Arc<Surface>,
    pub report: RenderReport,
}

pub enum TextComposerRef<'a> {
    Owned(&'a mut TextComposer),

    Shared(std::cell::RefMut<'a, TextComposer>),
}

impl std::ops::Deref for TextComposerRef<'_> {
    type Target = TextComposer;

    fn deref(&self) -> &TextComposer {
        match self {
            Self::Owned(composer) => composer,
            Self::Shared(composer) => composer,
        }
    }
}

impl std::ops::DerefMut for TextComposerRef<'_> {
    fn deref_mut(&mut self) -> &mut TextComposer {
        match self {
            Self::Owned(composer) => composer,
            Self::Shared(composer) => composer,
        }
    }
}

pub trait FrameRenderer {
    fn text_composer(&mut self) -> TextComposerRef<'_>;

    fn install_surface_sink(&mut self, _state: &std::rc::Rc<std::cell::RefCell<yu_gfx::GfxState>>) -> bool {
        false
    }
    fn reset(&mut self);
    fn preload_assets(&mut self, keys: &[Vec<u8>]) -> (u64, u64);
    fn asset_cached(&self, key: &[u8]) -> bool;
    fn prefetch_assets(&mut self, keys: &[Vec<u8>]) -> u64;
    fn prefetch_enabled(&self) -> bool;
    fn warm_text(&mut self);
    fn textures_mut(&mut self) -> &mut TextureStore;
    fn render(&mut self, frame: &CompositorFrame) -> Result<FrameRenderOutput, Diag>;

    fn extend_warm_uploads(&mut self, keys: &[Vec<u8>]) {
        let _ = keys;
    }

    fn prefetch_text(&mut self, texts: &[Vec<u8>], style: &yu_gfx::TextStyle) {
        let _ = (texts, style);
    }

    fn set_glyph_sheet(&mut self, bytes: yu_font::SheetBytes) -> Result<(), String> {
        let _ = bytes;
        Ok(())
    }

    fn prefetch_text_page(&mut self, bytes: &[u8], style: &yu_gfx::TextStyle) {
        let _ = (bytes, style);
    }

    fn add_font_bytes(&mut self, bytes: &[Arc<Vec<u8>>]) {
        self.text_composer().add_font_bytes(bytes);
    }

    fn set_default_font(&mut self, family: Option<String>) {
        self.text_composer().set_default_font(family);
    }

    fn host_default_cp932(&mut self) -> Option<Vec<u8>> {
        self.text_composer().host_default_cp932()
    }

    fn engine_default_names_cp932(&mut self) -> Vec<Vec<u8>> {
        self.text_composer().engine_default_names_cp932()
    }

    fn set_text_tunnel(&mut self, tunnel: Option<yu_format::text::TunnelTable>) {
        self.text_composer().set_tunnel(tunnel);
    }

    fn font_families(&mut self) -> Vec<Vec<u8>> {
        self.text_composer().catalog_cp932()
    }

    fn as_wgpu(&self) -> Option<&WgpuRenderer> {
        None
    }

    fn as_wgpu_mut(&mut self) -> Option<&mut WgpuRenderer> {
        None
    }

    fn snapshot_source(&self) -> Option<Box<dyn SnapshotSource>> {
        None
    }

    fn refresh_snapshot_registry(&mut self) {}

    fn read_snapshot(&mut self, id: yu_gfx::CopyId) -> Option<Surface> {
        let _ = id;
        None
    }
}

impl FrameRenderer for WgpuRenderer {
    fn text_composer(&mut self) -> TextComposerRef<'_> {
        WgpuRenderer::text_composer(self)
    }

    fn install_surface_sink(&mut self, state: &std::rc::Rc<std::cell::RefCell<yu_gfx::GfxState>>) -> bool {
        match WgpuRenderer::install_surface_sink(self, state) {
            Ok(()) => true,
            Err(diag) => {
                log::warn!(target: "yu-render", "[surface-sink] gpu command sink unavailable: {diag}");
                false
            }
        }
    }

    fn reset(&mut self) {
        WgpuRenderer::reset(self);
    }

    fn preload_assets(&mut self, keys: &[Vec<u8>]) -> (u64, u64) {
        WgpuRenderer::preload_assets(self, keys)
    }

    fn asset_cached(&self, key: &[u8]) -> bool {
        WgpuRenderer::asset_cached(self, key)
    }

    fn prefetch_assets(&mut self, keys: &[Vec<u8>]) -> u64 {
        WgpuRenderer::prefetch_assets(self, keys)
    }

    fn prefetch_enabled(&self) -> bool {
        WgpuRenderer::prefetch_enabled(self)
    }

    fn warm_text(&mut self) {
        WgpuRenderer::warm_text(self);
    }

    fn textures_mut(&mut self) -> &mut TextureStore {
        WgpuRenderer::textures_mut(self)
    }

    fn render(&mut self, frame: &CompositorFrame) -> Result<FrameRenderOutput, Diag> {
        let out = WgpuRenderer::render_frame_streaming(self, frame)?;
        Ok(FrameRenderOutput {
            surface: out.surface,
            report: out.report,
        })
    }

    fn extend_warm_uploads(&mut self, keys: &[Vec<u8>]) {
        WgpuRenderer::extend_warm_uploads(self, keys);
    }

    fn prefetch_text(&mut self, texts: &[Vec<u8>], style: &yu_gfx::TextStyle) {
        WgpuRenderer::prefetch_text(self, texts, style);
    }

    fn set_glyph_sheet(&mut self, bytes: yu_font::SheetBytes) -> Result<(), String> {
        self.text_composer().set_glyph_sheet(bytes)
    }

    fn prefetch_text_page(&mut self, bytes: &[u8], style: &yu_gfx::TextStyle) {
        WgpuRenderer::prefetch_text_page(self, bytes, style);
    }

    fn as_wgpu(&self) -> Option<&WgpuRenderer> {
        Some(self)
    }

    fn as_wgpu_mut(&mut self) -> Option<&mut WgpuRenderer> {
        Some(self)
    }

    fn snapshot_source(&self) -> Option<Box<dyn SnapshotSource>> {
        Some(WgpuRenderer::snapshot_source(self))
    }

    fn refresh_snapshot_registry(&mut self) {
        WgpuRenderer::refresh_snapshot_registry(self);
    }

    fn read_snapshot(&mut self, id: yu_gfx::CopyId) -> Option<Surface> {
        WgpuRenderer::read_snapshot(self, id)
    }
}
