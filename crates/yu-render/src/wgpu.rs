#![forbid(unsafe_code)]
#![allow(clippy::result_large_err)]

mod context;
mod render;
mod warm;

pub mod device;
pub mod passes;
pub mod pipelines;
pub(crate) mod plan;
pub mod readback;
mod shaders;
pub mod surfaces;
pub mod text_gpu;
pub mod textures;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

pub use device::AdapterSummary;
pub use device::DeviceOptions;
pub use device::GpuBackend;
pub use device::GpuContext;
pub use readback::ReadbackCache;
pub use textures::GpuTexture;
pub use textures::RenderTarget;
pub use textures::TextureCache;
use yu_diag::Diag;
use yu_gfx::BlendMode;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;
use yu_gfx::Viewport;

pub use crate::core::AssetIssue;
pub use crate::core::RenderReport;
pub use crate::core::SkippedOp;
pub use crate::core::Surface;
pub use crate::core::TextureStore;
use crate::wgpu::device::backend_name;
use crate::wgpu::passes::PlannedTarget;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::Vertex;

#[derive(Clone, Copy, Debug, Default)]
pub struct TextureInventory {
    pub textures: usize,
    pub bytes: usize,
    pub frozen_versions: usize,
    pub registered_versions: usize,
    pub surface_owner_ids: usize,
    pub uploads: u64,
    pub upload_bytes: u64,
    pub asset_upload_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct GpuStats {
    pub adapter: AdapterSummary,

    pub draw_calls: u64,

    pub texture_uploads: u64,

    pub upload_bytes: u64,

    pub total_texture_uploads: u64,

    pub total_upload_bytes: u64,

    pub pipelines_created: u64,

    pub bind_groups_created: u64,

    pub pipelines: usize,

    pub bind_groups: usize,

    pub cached_textures: usize,

    pub offscreen_targets: usize,

    pub layer_composites: usize,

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScaleFilter {
    Sharp,

    Bicubic,
}

struct VertexBufferSlot {
    buffer: wgpu::Buffer,
    capacity: u64,
}

struct WgpuSnapshotSource {
    ctx: GpuContext,
    readback: readback::ReadbackCache,
    registry: Rc<RefCell<BTreeMap<CopyId, Rc<surfaces::TexRef>>>>,

    screen_surface: Rc<RefCell<Option<surfaces::TexRef>>>,
}

impl crate::core::SnapshotSource for WgpuSnapshotSource {
    fn read(&mut self, id: CopyId) -> Option<Surface> {
        let (width, height, texture) = {
            let registry = self.registry.borrow();
            let target = registry.get(&id)?;
            (target.width, target.height, target.texture.clone())
        };
        let encoder = self.ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("yu-backend-wgpu snapshot source"),
        });
        self.readback.read_now(&self.ctx, &texture, width, height, encoder).ok()
    }

    fn read_screen(&mut self) -> Option<Surface> {
        let (width, height, texture) = {
            let screen = self.screen_surface.borrow();
            let target = screen.as_ref()?;
            (target.width, target.height, target.texture.clone())
        };
        let encoder = self.ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("yu-backend-wgpu screen source"),
        });
        let surface = self
            .readback
            .read_now(&self.ctx, &texture, width, height, encoder)
            .ok()?;
        Some(surface)
    }
}

pub struct WgpuRenderer {
    ctx: GpuContext,
    pub textures: TextureStore,
    pub gpu_textures: TextureCache,
    pipelines: PipelineCache,
    pub targets: TargetSet,
    vertex_buffer: Option<VertexBufferSlot>,
    readback: ReadbackCache,

    scale_readback: ReadbackCache,

    snapshot_readback: ReadbackCache,

    frame_copy_bytes: u64,
    frame_copy_count: u64,
    total_draw_calls: u64,

    surfaces: LayerSurfaces,

    text_uploads: plan::TextUploads,
    source_text_uploads: plan::TextUploads,

    backbuffer: Option<Arc<Surface>>,

    backbuffer_gpu: Option<(u64, u64)>,

    screen_surface: Rc<RefCell<Option<surfaces::TexRef>>>,

    text: crate::core::TextComposer,

    text_gpu: Option<text_gpu::TextGpuRenderer>,

    snapshot_registry: Rc<RefCell<BTreeMap<CopyId, Rc<surfaces::TexRef>>>>,

    snapshot_registry_rev: std::cell::Cell<u64>,

    live_tex_scratch: std::collections::BTreeSet<u64>,

    last_surface_released: u64,
    pub warm_requests: std::vec::IntoIter<Vec<u8>>,
    pub warm_uploads: std::collections::VecDeque<Vec<u8>>,

    last_phases: crate::core::RenderPhases,

    force_bilinear_scale: bool,

    pub tuning: crate::core::RenderTuning,
}

fn frame_needs_cpu_backbuffer(frame: &yu_gfx::CompositorFrame) -> bool {
    for pass in &frame.passes {
        for op in &pass.ops {
            let yu_gfx::Op::Copy(copy) = op else {
                continue;
            };
            if !matches!(copy.source, yu_gfx::CopySource::Group(_)) {
                continue;
            }
            if !frame.screen_snapshots.contains_key(&copy.id) {
                return true;
            }
        }
    }
    false
}
