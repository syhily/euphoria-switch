mod atlas;
mod build;
mod encode;

use std::collections::BTreeMap;
use std::rc::Rc;

use atlas::GlyphAtlas;
pub use atlas::GlyphKeyCache;
use atlas::atlas_page_bytes;
use yu_diag::Diag;
use yu_gfx::LayerId;

use crate::wgpu::device::GpuContext;
use crate::wgpu::surfaces::TexRef;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuDraw {
    x: i32,
    y: i32,
    w: u32,
    h: u32,

    ax: u32,
    ay: u32,
    blend: u32,
    pad: u32,
}

pub(crate) struct TextGpuJob {
    pub base: Rc<TexRef>,
    pub target: Rc<TexRef>,
    bind_group: wgpu::BindGroup,
    pub draw_count: u32,
    pub glyphs: u32,
    pub copy_base: bool,
}

struct Entry {
    identity: u64,
    target: Rc<TexRef>,
    bytes: usize,
    last_use: u64,
}

struct TextJobSlot {
    draw_buf: wgpu::Buffer,
    draw_cap: u64,
    count_buf: wgpu::Buffer,
    bind_key: Option<(u64, usize)>,
    bind_group: Option<wgpu::BindGroup>,
}

pub(crate) struct TextGpuRenderer {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    cache: BTreeMap<LayerId, Entry>,
    atlas: GlyphAtlas,
    job_slots: Vec<TextJobSlot>,
    next_slot: usize,
    clock: u64,
    pub total_jobs: u64,
    pub total_glyphs: u64,
    pub total_draws: u64,
}

pub(super) const TEXT_GPU_BUDGET_BYTES: usize = 128 * 1024 * 1024;
pub(super) const TEXT_GPU_MAX_ENTRIES: usize = 32;

impl TextGpuRenderer {
    pub fn new(ctx: &GpuContext) -> Result<Self, Diag> {
        let error_scope = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("yu-backend-wgpu text glyph"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/text_glyph.wgsl").into()),
        });
        let layout = ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("yu-backend-wgpu text glyph layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::ReadWrite,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("yu-backend-wgpu text glyph pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = ctx.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("yu-backend-wgpu text glyph pipeline"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        if let Some(error) = pollster::block_on(error_scope.pop()) {
            return Err(
                Diag::fatal(crate::wgpu::device::code::TARGET, yu_diag::Boundary::Platform)
                    .with_detail(format!("GPU text pipeline creation failed: {error}")),
            );
        }
        Ok(Self {
            pipeline,
            layout,
            cache: BTreeMap::new(),
            atlas: GlyphAtlas::new(),
            job_slots: Vec::new(),
            next_slot: 0,
            clock: 0,
            total_jobs: 0,
            total_glyphs: 0,
            total_draws: 0,
        })
    }

    pub fn begin_frame(&mut self) {
        self.atlas.begin_frame();
        self.next_slot = 0;
    }

    pub fn visit_textures(&self, visit: &mut impl FnMut(u64, usize)) {
        for entry in self.cache.values() {
            visit(entry.target.id, entry.target.bytes());
        }
    }

    pub fn atlas_usage(&self) -> (usize, usize) {
        let pages = self.atlas.pages.len();
        (pages, pages * atlas_page_bytes())
    }

    pub fn atlas_stats(&self) -> String {
        self.atlas.stats()
    }

    pub fn cached(&mut self, layer: &LayerId, identity: u64) -> Option<Rc<TexRef>> {
        let entry = self.cache.get_mut(layer)?;
        if entry.identity != identity {
            return None;
        }
        self.clock += 1;
        entry.last_use = self.clock;
        Some(Rc::clone(&entry.target))
    }

    pub fn clear(&mut self) {
        self.cache.clear();
        self.job_slots.clear();
        self.next_slot = 0;
        self.atlas = GlyphAtlas::new();
    }
}
