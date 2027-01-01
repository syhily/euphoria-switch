use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::rc::Weak;

use yu_gfx::FrozenSurface;
use yu_gfx::WeakStorageHandle;
use yu_gfx::surface::version::gpu_surface_with_region;

use crate::wgpu::device::GpuContext;
use crate::wgpu::exact_compose::ExactComposer;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::readback::ReadbackCache;
use crate::wgpu::surface_sink::SurfaceSinkStats;
use crate::wgpu::surface_sink::inputs::FillInput;
use crate::wgpu::surface_sink::inputs::FillKey;
use crate::wgpu::surface_sink::inputs::ResidentTexture;
use crate::wgpu::surface_sink::inputs::UploadKey;
use crate::wgpu::surface_sink::inputs::UploadedInput;
use crate::wgpu::surface_sink::text::PendingText;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;

pub(crate) const VERTEX_IDLE_FLUSHES: u32 = 16;

pub(crate) const VERTEX_IDLE_CAPACITY: u64 = 64 * 1024;

pub(crate) struct VertexSlot {
    pub(crate) buffer: wgpu::Buffer,

    pub(crate) capacity: u64,

    pub(crate) cursor: u64,
}

pub(crate) struct ProducedTexture {
    pub(crate) tick: u64,
    pub(crate) identity: usize,
    pub(crate) source: WeakStorageHandle,
    pub(crate) texture: Rc<TexRef>,
}

pub struct SinkShared {
    pub(crate) pipelines: PipelineCache,

    pub(crate) exact: Option<ExactComposer>,
    pub(crate) gpu: TextureCache,
    pub(crate) targets: TargetSet,
    pub(crate) surfaces: LayerSurfaces,
    pub(crate) readback: ReadbackCache,
    pub(crate) vertices: Option<VertexSlot>,
    pub(crate) vertex_idle: u32,
    pub(crate) encoder: Option<wgpu::CommandEncoder>,
    pub(crate) uploads: HashMap<UploadKey, UploadedInput>,
    pub(crate) fill_inputs: HashMap<FillKey, FillInput>,
    pub(crate) input_bytes: usize,
    pub(crate) input_budget: usize,
    pub(crate) input_clock: u64,
    pub(crate) resident: HashMap<usize, ResidentTexture>,
    pub(crate) text_versions: HashMap<usize, PendingText>,
    pub(crate) outbound: Vec<u64>,
    pub(crate) produced: Vec<ProducedTexture>,
    pub(crate) pending: Option<ProducedTexture>,
    pub(crate) readback_samples: std::collections::VecDeque<u64>,
    pub(crate) resample_map_bytes: usize,

    pub(crate) pool_created: u64,

    pub(crate) pool_reused: u64,
    pub(crate) tick: u64,
    pub(crate) owner: Weak<RefCell<SinkShared>>,
    pub(crate) text: Rc<RefCell<crate::core::TextComposer>>,
    pub(crate) text_gpu: Rc<RefCell<crate::wgpu::text_gpu::TextGpuRenderer>>,

    pub stats: SurfaceSinkStats,

    // Vulkan destroys the device when its last handle drops and wgpu frees a texture in its own Drop, so the
    // context must outlive every resource field: struct fields drop in declaration order.
    pub(crate) ctx: GpuContext,
}

impl Drop for SinkShared {
    fn drop(&mut self) {
        self.ctx.drain();
    }
}

impl SinkShared {
    pub(crate) fn stage_output(&mut self, surface: &FrozenSurface, texture: Rc<TexRef>) {
        self.pending = match surface {
            FrozenSurface::Asset(asset) => Some(ProducedTexture {
                tick: self.tick,
                identity: asset.storage_identity(),
                source: asset.weak_storage_handle(),
                texture,
            }),
            FrozenSurface::Fill(_) => None,
        };
    }

    pub(crate) fn gpu_output(
        &self,
        texture: &Rc<TexRef>,
        canvas: yu_gfx::SizeU32,
        display: yu_gfx::SizeU32,
    ) -> Rc<FrozenSurface> {
        Rc::new(gpu_surface_with_region(
            canvas,
            display,
            self.readable(texture),
            Some(self.readable_region(texture)),
        ))
    }

    pub fn take_produced(&mut self) -> Vec<(usize, Rc<TexRef>)> {
        self.finish_text();
        std::mem::take(&mut self.produced)
            .into_iter()
            .filter(|produced| produced.source.is_alive())
            .map(|produced| (produced.identity, produced.texture))
            .collect()
    }
}
