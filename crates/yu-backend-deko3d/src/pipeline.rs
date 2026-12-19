use std::boxed::Box;
use std::sync::Arc;
use std::vec::Vec;

use naga::back::glsl;
use wgpu_hal as hal;
use wgpu_types as wgt;

use crate::ffi::DK_NUM_TEXTURE_BINDINGS;
use crate::ffi::DkBlendState;
use crate::ffi::DkColorState;
use crate::ffi::DkColorWriteState;
use crate::ffi::DkDepthStencilState;
use crate::ffi::DkGpuAddr;
use crate::ffi::DkMultisampleState;
use crate::ffi::DkPrimitive;
use crate::ffi::DkRasterizerState;
use crate::ffi::DkShader;
use crate::ffi::DkVtxAttribState;
use crate::ffi::DkVtxBufferState;

pub(crate) const FIRST_INSTANCE_SLOT: u32 = yu_shader::FIRST_INSTANCE_SLOT;

pub(crate) const PUSH_CONSTANT_SLOT: u32 = yu_shader::PUSH_CONSTANT_SLOT;

pub(crate) const PUSH_CONSTANT_OFFSET: u64 = 256;
pub(crate) const PUSH_CONSTANT_SIZE: u32 = 256;

mod build;
mod convert;
mod resources;
mod shader;

#[derive(Debug)]
pub struct ShaderModule {
    pub(crate) naga: hal::NagaShader,
}

#[derive(Debug)]
pub struct BindGroupLayout {
    pub(crate) entries: Arc<[wgt::BindGroupLayoutEntry]>,
}

#[derive(Debug)]
pub(crate) struct GroupLayout {
    pub(crate) slots: Box<[u8]>,
}

#[derive(Debug)]
pub struct PipelineLayout {
    pub(crate) groups: Box<[GroupLayout]>,
    binding_map: glsl::BindingMap,
}

impl PipelineLayout {
    fn slot(&self, br: &naga::ResourceBinding) -> u8 {
        self.groups[br.group as usize].slots[br.binding as usize]
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Kind {
    Uniform { gpu: DkGpuAddr, size: u32, dynamic: bool },
    Storage { gpu: DkGpuAddr, size: u32, dynamic: bool },
    SampledTexture { descriptor: u32 },
    StorageImage { descriptor: u32 },
    BoundSampler { descriptor: u32 },
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct BoundResource {
    pub(crate) binding: u32,
    pub(crate) array_index: u8,
    pub(crate) kind: Kind,
}

#[derive(Debug)]
pub struct BindGroup {
    pub(crate) resources: Box<[BoundResource]>,
}

#[derive(Debug)]
pub struct Sampler {
    pub(crate) descriptor: u32,
}

#[derive(Debug)]
pub(crate) struct CompiledStage {
    pub(crate) shader: Box<DkShader>,

    pub(crate) cost: (u32, u32, u32),
}

#[derive(Debug, Default, Clone)]
pub(crate) struct Sampling {
    pub(crate) textures: Vec<(u8, u8, Option<u8>)>,
    pub(crate) images: Vec<u8>,
}

const SPLIT_GROUP: u32 = 0xffff;

const LAST_UNIT: u8 = DK_NUM_TEXTURE_BINDINGS as u8 - 1;

#[derive(Debug)]
pub struct RenderPipeline {
    pub(crate) vs: CompiledStage,
    pub(crate) fs: Option<CompiledStage>,
    pub(crate) sampling: Sampling,
    pub(crate) first_instance: bool,
    pub(crate) push_constants: bool,
    pub(crate) primitive: DkPrimitive,
    pub(crate) strip: bool,
    pub(crate) rasterizer: DkRasterizerState,
    pub(crate) multisample: DkMultisampleState,
    pub(crate) sample_mask: u32,
    pub(crate) color: DkColorState,
    pub(crate) color_write: DkColorWriteState,
    pub(crate) blends: Vec<DkBlendState>,
    pub(crate) depth: DkDepthStencilState,
    pub(crate) depth_bias: (f32, f32, f32),
    pub(crate) stencil: (u8, u8),
    pub(crate) attribs: Vec<DkVtxAttribState>,
    pub(crate) vertex_buffers: Vec<DkVtxBufferState>,
}

#[derive(Debug)]
pub struct ComputePipeline {
    pub(crate) cs: CompiledStage,
    pub(crate) push_constants: bool,
    pub(crate) sampling: Sampling,
}

unsafe impl Send for RenderPipeline {}
unsafe impl Sync for RenderPipeline {}
unsafe impl Send for ComputePipeline {}
unsafe impl Sync for ComputePipeline {}
