use crate::wgpu::WgpuRenderer;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheCounts {
    pub pipelines: usize,

    pub bind_groups: usize,

    pub pipelines_created: u64,

    pub bind_groups_created: u64,

    pub gpu_textures: usize,

    pub snapshots: usize,

    pub hal_textures: usize,

    pub hal_views: usize,

    pub hal_buffers: usize,

    pub hal_bind_groups: usize,

    pub hal_encoders: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuMemory {
    pub texture_cache: usize,

    pub texture_prefetch: usize,

    pub composed_text: u64,

    pub text_bases: u64,

    pub glyph_sheet_blocks: usize,

    pub host_fonts: usize,

    pub total: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextureCensus {
    pub registry: usize,

    pub registry_bytes: usize,

    pub parked: usize,

    pub parked_bytes: usize,

    pub idle_pool: usize,

    pub idle_pool_bytes: usize,

    pub hal_textures: usize,

    pub hal_views: usize,

    pub hal_bind_groups: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpuMemory {
    pub targets: usize,

    pub surfaces: usize,

    pub textures: usize,

    pub sink: usize,

    pub sink_textures: usize,

    pub sink_targets: usize,

    pub sink_exact: usize,

    pub sink_inputs: usize,

    pub sink_produced: usize,

    pub readback: usize,

    pub text: usize,

    pub vertices: usize,

    pub text_uploads: usize,

    pub composer: usize,

    pub uniform_buffers: usize,

    pub unaccounted_groups: usize,

    pub total: usize,
}

impl WgpuRenderer {
    #[must_use]
    pub fn gpu_memory(&self) -> GpuMemory {
        let sink = self.surface_sink.as_ref().map(|shared| shared.borrow().memory_bytes());
        let targets = self.gpu.targets.allocated_bytes();
        let surfaces = self.gpu.surfaces.resident_bytes();
        let textures = self.gpu.gpu_textures.live_bytes();
        let (sink_textures, sink_targets, sink_exact, sink_inputs, sink_produced) =
            sink.as_ref().map_or((0, 0, 0, 0, 0), |memory| {
                (
                    memory.textures,
                    memory.targets,
                    memory.exact,
                    memory.inputs,
                    memory.produced,
                )
            });
        let sink = sink.map_or(0, |memory| {
            memory.surfaces
                + memory.textures
                + memory.readback
                + memory.vertices
                + memory.exact
                + memory.targets
                + memory.produced
                + memory.inputs
        });
        let readback = (self.readback.capacity() + self.snapshot_readback.capacity()) as usize;
        let text = self.text_gpu.borrow().live_bytes();
        let vertices = self.vertex_buffer.as_ref().map_or(0, |slot| slot.capacity as usize);
        let unaccounted_groups = self.pinned_groups();
        let text_uploads = self.text_uploads.live_bytes() + self.source_text_uploads.live_bytes();
        let composer = self.exact_composer.as_ref().map_or(0, |composer| composer.live_bytes());
        let uniform_buffers = self.gpu.pipelines.uniform_bytes();
        let total = targets
            + surfaces
            + textures
            + sink
            + readback
            + text
            + vertices
            + text_uploads
            + composer
            + uniform_buffers;
        GpuMemory {
            targets,
            surfaces,
            textures,
            sink,
            sink_textures,
            sink_targets,
            sink_exact,
            sink_inputs,
            sink_produced,
            readback,
            text,
            vertices,
            text_uploads,
            composer,
            uniform_buffers,
            unaccounted_groups,
            total,
        }
    }

    #[must_use]
    pub fn cpu_memory(&self) -> CpuMemory {
        let (composed_text, text_bases, glyph_sheet_blocks, host_fonts) = self.text.borrow().cpu_bytes();
        let texture_prefetch = self.textures.prefetch_bytes();
        let total = self.textures.resident_bytes()
            + texture_prefetch
            + composed_text as usize
            + text_bases as usize
            + glyph_sheet_blocks
            + host_fonts;
        CpuMemory {
            texture_cache: self.textures.resident_bytes(),
            texture_prefetch,
            composed_text,
            text_bases,
            glyph_sheet_blocks,
            host_fonts,
            total,
        }
    }

    pub fn texture_registry(&self) -> std::collections::BTreeMap<u64, Vec<yu_gfx::PixelHolder>> {
        crate::wgpu::surfaces::gpu_pixel_registry_by_id()
    }

    #[must_use]
    pub fn queue_flights(&self) -> crate::wgpu::device::QueueFlights {
        self.gpu.ctx.queue_flights()
    }

    #[must_use]
    pub fn texture_census(&self) -> TextureCensus {
        let counts = self.cache_counts();
        let registry = crate::wgpu::surfaces::gpu_pixel_registry();
        let mut census = TextureCensus {
            hal_textures: counts.hal_textures,
            hal_views: counts.hal_views,
            hal_bind_groups: counts.hal_bind_groups,
            registry: registry.textures,
            registry_bytes: registry.bytes,
            ..TextureCensus::default()
        };
        let mut seen = crate::wgpu::surfaces::gpu_pixel_live_ids();
        let mut park = |id: u64, bytes: usize| {
            if seen.insert(id) {
                census.parked += 1;
                census.parked_bytes = census.parked_bytes.saturating_add(bytes);
            }
        };
        self.gpu.targets.parked_textures(&mut park);
        self.text_gpu.borrow().parked_textures(&mut park);
        if let Some(composer) = &self.exact_composer {
            composer.parked_textures(&mut park);
        }
        if let Some(shared) = &self.surface_sink {
            shared.borrow().parked_textures(&mut park);
        }
        let mut idle = |(count, bytes): (usize, usize)| {
            census.idle_pool += count;
            census.idle_pool_bytes = census.idle_pool_bytes.saturating_add(bytes);
        };
        idle(self.gpu.surfaces.idle_pool());
        idle(self.gpu.gpu_textures.idle_pool());
        if let Some(shared) = &self.surface_sink {
            idle(shared.borrow().surfaces.idle_pool());
            idle(shared.borrow().idle_pool());
        }
        census
    }

    pub fn texture_holders(&self, id: u64) -> Vec<yu_gfx::PixelHolder> {
        crate::wgpu::surfaces::gpu_pixel_holders_by_id(id)
    }

    pub fn cache_counts(&self) -> CacheCounts {
        let hal = self.gpu.ctx.device.get_internal_counters().hal;
        macro_rules! count {
            ($counter:expr) => {
                $counter.read().max(0) as usize
            };
        }
        CacheCounts {
            pipelines: self.gpu.pipelines.pipelines(),
            bind_groups: self.gpu.pipelines.bind_group_count(),
            pipelines_created: self.gpu.pipelines.total_pipelines_created,
            bind_groups_created: self.gpu.pipelines.total_bind_groups_created,
            gpu_textures: self.gpu.gpu_textures.cached_textures(),
            snapshots: self.gpu.targets.snapshot_count(),
            hal_textures: count!(hal.textures),
            hal_views: count!(hal.texture_views),
            hal_buffers: count!(hal.buffers),
            hal_bind_groups: count!(hal.bind_groups),
            hal_encoders: count!(hal.command_encoders),
        }
    }
}
