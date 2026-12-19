mod atlas;

use std::collections::BTreeMap;
use std::rc::Rc;

use atlas::GlyphAtlas;
pub use atlas::GlyphKeyCache;
use atlas::atlas_page_bytes;
use yu_diag::Diag;
use yu_gfx::LayerId;

use crate::wgpu::device::GpuContext;
use crate::wgpu::surfaces::LayerSurfaces;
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
    pub(crate) fn new(ctx: &GpuContext) -> Result<Self, Diag> {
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

    pub(crate) fn begin_frame(&mut self) {
        self.atlas.begin_frame();
        self.next_slot = 0;
    }

    pub(crate) fn visit_textures(&self, visit: &mut impl FnMut(u64, usize)) {
        for entry in self.cache.values() {
            visit(entry.target.id, entry.target.bytes());
        }
    }

    pub(crate) fn atlas_usage(&self) -> (usize, usize) {
        let pages = self.atlas.pages.len();
        (pages, pages * atlas_page_bytes())
    }

    pub(crate) fn atlas_stats(&self) -> String {
        self.atlas.stats()
    }

    pub(crate) fn cached(&mut self, layer: &LayerId, identity: u64) -> Option<Rc<TexRef>> {
        let entry = self.cache.get_mut(layer)?;
        if entry.identity != identity {
            return None;
        }
        self.clock += 1;
        entry.last_use = self.clock;
        Some(Rc::clone(&entry.target))
    }

    pub(crate) fn clear(&mut self) {
        self.cache.clear();
        self.job_slots.clear();
        self.next_slot = 0;
        self.atlas = GlyphAtlas::new();
    }

    pub(crate) fn build(
        &mut self,
        ctx: &GpuContext,
        surfaces: &mut LayerSurfaces,
        layer: &LayerId,
        identity: u64,
        base: Rc<TexRef>,
        placements: &[crate::core::GlyphPlacement],
    ) -> Result<(Rc<TexRef>, Vec<TextGpuJob>), String> {
        if placements.is_empty() {
            return Err("text.gpu.no_glyphs".to_string());
        }
        let width = base.width;
        let height = base.height;

        let reused = self
            .cache
            .get(layer)
            .filter(|entry| entry.target.width == width && entry.target.height == height && entry.target.id != base.id)
            .map(|entry| Rc::clone(&entry.target));
        let target = match reused {
            Some(target) => target,
            None => surfaces.acquire(ctx, width, height, "text_gpu")?,
        };

        let mut by_page: BTreeMap<usize, Vec<GpuDraw>> = BTreeMap::new();
        let mut glyph_keys = GlyphKeyCache::with_capacity(placements.len());
        for placement in placements {
            let key = glyph_keys.key_for(&placement.image);
            let (page, ax, ay, glyph_w, glyph_h) = self.atlas.ensure(ctx, key, &placement.image)?;
            by_page.entry(page).or_default().push(GpuDraw {
                x: placement.x,
                y: placement.y,
                w: glyph_w,
                h: glyph_h,
                ax,
                ay,
                blend: u32::from(placement.blend),
                pad: 0,
            });
        }
        let mut jobs = Vec::with_capacity(by_page.len());
        let mut copy_base = true;
        let mut draw_bytes_total = 0usize;
        for (page, draws) in by_page {
            let draw_bytes = (draws.len() * std::mem::size_of::<GpuDraw>()).max(4) as u64;
            draw_bytes_total += draw_bytes as usize;
            let slot_idx = self.next_slot;
            self.next_slot += 1;
            if slot_idx == self.job_slots.len() {
                let draw_cap = draw_bytes.next_power_of_two().max(4096);
                let draw_buf = ctx.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("yu-backend-wgpu text draws"),
                    size: draw_cap,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let count_buf = ctx.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("yu-backend-wgpu text draw count"),
                    size: 4,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.job_slots.push(TextJobSlot {
                    draw_buf,
                    draw_cap,
                    count_buf,
                    bind_key: None,
                    bind_group: None,
                });
            }
            let slot = &mut self.job_slots[slot_idx];
            if draw_bytes > slot.draw_cap {
                let draw_cap = draw_bytes.next_power_of_two();
                slot.draw_buf = ctx.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("yu-backend-wgpu text draws"),
                    size: draw_cap,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                slot.draw_cap = draw_cap;
                slot.bind_key = None;
                slot.bind_group = None;
            }
            ctx.queue.write_buffer(&slot.draw_buf, 0, bytemuck::cast_slice(&draws));
            let draw_count = draws.len() as u32;
            ctx.queue.write_buffer(&slot.count_buf, 0, &draw_count.to_le_bytes());
            let bind_key = (target.id, page);
            if slot.bind_key != Some(bind_key) || slot.bind_group.is_none() {
                slot.bind_group = Some(ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("yu-backend-wgpu text glyph bind group"),
                    layout: &self.layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&target.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&self.atlas.pages[page].view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: slot.draw_buf.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: slot.count_buf.as_entire_binding(),
                        },
                    ],
                }));
                slot.bind_key = Some(bind_key);
            }
            let bind_group = slot.bind_group.as_ref().expect("bind group created above").clone();
            jobs.push(TextGpuJob {
                base: Rc::clone(&base),
                target: Rc::clone(&target),
                bind_group,
                draw_count,
                glyphs: if copy_base { glyph_keys.unique_len() as u32 } else { 0 },
                copy_base,
            });
            copy_base = false;
        }
        let bytes = (width as usize) * (height as usize) * 4 + draw_bytes_total;
        self.clock += 1;
        self.cache.insert(
            layer.clone(),
            Entry {
                identity,
                target: Rc::clone(&target),
                bytes,
                last_use: self.clock,
            },
        );
        self.evict();
        self.total_jobs += jobs.len() as u64;
        self.total_glyphs += glyph_keys.unique_len() as u64;
        self.total_draws += placements.len() as u64;
        Ok((target, jobs))
    }

    fn evict(&mut self) {
        while self.cache.len() > TEXT_GPU_MAX_ENTRIES
            || self.cache.values().map(|e| e.bytes).sum::<usize>() > TEXT_GPU_BUDGET_BYTES
        {
            let victim = self
                .cache
                .iter()
                .min_by_key(|(_, entry)| entry.last_use)
                .map(|(id, _)| id.clone());
            let Some(victim) = victim else {
                break;
            };
            if let Some(removed) = self.cache.remove(&victim) {
                let target_id = removed.target.id;
                for slot in &mut self.job_slots {
                    if slot.bind_key.is_some_and(|(id, _)| id == target_id) {
                        slot.bind_key = None;
                        slot.bind_group = None;
                    }
                }
            }
        }
    }

    pub(crate) fn encode(&self, jobs: &[TextGpuJob], encoder: &mut wgpu::CommandEncoder) {
        for job in jobs {
            if job.copy_base && job.base.id != job.target.id {
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &job.base.texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &job.target.texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d {
                        width: job.base.width,
                        height: job.base.height,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
        for job in jobs {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("yu-backend-wgpu text glyph pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &job.bind_group, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
    }
}
