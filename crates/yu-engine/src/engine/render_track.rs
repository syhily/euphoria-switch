use std::sync::Arc;

use yu_gfx::CompositorFrame;
use yu_gfx::Viewport;
use yu_render::core::Surface;
use yu_render::driver::FrameRenderer;

use crate::engine::RenderOutputCache;

pub struct RenderTrack {
    pub(crate) renderer: Box<dyn FrameRenderer>,

    pub(crate) last_render_out: RenderOutputCache,

    pub(crate) viewport: Viewport,

    pub last_frame: Option<CompositorFrame>,

    pub last_surface: Option<Arc<Surface>>,

    pub(crate) last_render: Option<Arc<yu_render::core::RenderReport>>,

    pub(crate) last_frame_build_ms: f64,
}
