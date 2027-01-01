#![forbid(unsafe_code)]

mod context;
pub mod device;
mod exact_compose;
pub(crate) mod frame;
pub mod pipelines;
pub mod presenter;
pub mod readback;
mod render;
mod surface_sink;
pub mod surfaces;
pub mod text_gpu;
pub mod textures;
mod warm;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

pub use device::AdapterSummary;
pub use device::DeviceOptions;
pub use device::GpuContext;
pub use readback::ReadbackCache;
pub use render::CacheCounts;
pub use render::CpuMemory;
pub use render::GpuBudgets;
pub use render::GpuMemory;
pub use surface_sink::CpuFallback;
pub use surface_sink::SinkShared;
pub use surface_sink::SurfaceSinkStats;
pub use surface_sink::WgpuSurfaceSink;
pub use textures::GpuTexture;
pub use textures::RenderTarget;
pub use textures::TextureCache;

pub use crate::core::AssetIssue;
pub use crate::core::RenderReport;
pub use crate::core::SkippedOp;
pub use crate::core::Surface;
pub use crate::core::TextureStore;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::textures::TargetSet;

#[derive(Clone, Debug)]
pub struct GpuStats {
    pub adapter: AdapterSummary,
    pub draw_calls: u64,
    pub upload_bytes: u64,
    pub total_upload_bytes: u64,
    pub pipelines_created: u64,
    pub bind_groups_created: u64,
    pub pipelines: usize,
    pub bind_groups: usize,
    pub cached_textures: usize,
    pub vertex_bytes: u64,
    pub readback_bytes: u64,
}
#[derive(Clone, Debug)]
pub struct WgpuRenderOutput {
    pub surface: Arc<Surface>,
    pub report: RenderReport,
    pub stats: GpuStats,
}
pub struct StreamingFrameOutput {
    pub surface: Arc<Surface>,
    pub report: RenderReport,
    pub stats: GpuStats,
    pub screen_id: u64,
    pub screen_width: u32,
    pub screen_height: u32,
}
struct VertexBufferSlot {
    buffer: wgpu::Buffer,
    capacity: u64,
}
pub struct WgpuRenderer {
    pub textures: TextureStore,
    exact_composer: Option<exact_compose::ExactComposer>,
    vertex_buffer: Option<VertexBufferSlot>,
    readback: ReadbackCache,
    snapshot_readback: ReadbackCache,
    frame_copy_bytes: u64,
    frame_copy_count: u64,
    total_draw_calls: u64,
    text_uploads: frame::TextUploads,
    source_text_uploads: frame::TextUploads,
    backbuffer: Option<Arc<Surface>>,
    backbuffer_gpu: Option<(u64, u64)>,
    screen_surface: Rc<RefCell<Option<surfaces::TexRef>>>,
    text: Rc<RefCell<crate::core::TextComposer>>,
    text_gpu: Rc<RefCell<text_gpu::TextGpuRenderer>>,
    live_tex_scratch: std::collections::BTreeSet<u64>,
    plan_scratch: frame::PlanScratch,
    last_surface_released: u64,
    pub warm_requests: std::vec::IntoIter<Vec<u8>>,
    pub warm_uploads: std::collections::VecDeque<Vec<u8>>,
    last_phases: crate::core::RenderPhases,
    pub tuning: crate::core::RenderTuning,
    screen_content: Option<frame::ScreenContent>,
    surface_sink: Option<Rc<RefCell<surface_sink::SinkShared>>>,
    surface_state: Option<Rc<RefCell<yu_gfx::GfxState>>>,
    surface_budget: Option<usize>,
    last_surface: Option<(yu_gfx::SurfaceStats, SurfaceSinkStats)>,

    // Every other field owns wgpu handles, so the context drops last (struct fields drop in declaration
    // order); Vulkan must destroy its resources before the device.
    gpu: GpuResources,
}

impl Drop for WgpuRenderer {
    fn drop(&mut self) {
        self.gpu.ctx.drain();
    }
}
pub(crate) struct GpuResources {
    pub(crate) pipelines: PipelineCache,
    pub(crate) gpu_textures: TextureCache,
    pub(crate) targets: TargetSet,
    pub(crate) surfaces: LayerSurfaces,

    // Vulkan destroys the device when its last handle drops and wgpu frees a texture in its own Drop, so the
    // context must outlive every resource field: struct fields drop in declaration order.
    pub(crate) ctx: GpuContext,
}
