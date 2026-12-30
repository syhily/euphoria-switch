use crate::wgpu::device::GpuContext;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;

pub(crate) struct GpuResources {
    pub(crate) ctx: GpuContext,
    pub(crate) pipelines: PipelineCache,
    pub(crate) gpu_textures: TextureCache,
    pub(crate) targets: TargetSet,
    pub(crate) surfaces: LayerSurfaces,
}
