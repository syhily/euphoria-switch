mod content;

use super::*;

pub struct LayerSurfaces {
    pub(super) layers: BTreeMap<LayerId, LayerState>,
    pub(super) pool: BTreeMap<(u32, u32), Vec<Rc<TexRef>>>,

    pub(super) content_trim: BTreeMap<(u64, u64, i64), Option<(i64, i64, i64, i64)>>,

    pub(super) checked_out: Vec<Rc<TexRef>>,
    pub(super) pending: std::collections::VecDeque<(u64, Rc<TexRef>)>,
    pub(super) pending_bytes: usize,
    pub(super) submitted: u64,
    pub(super) completed: Arc<AtomicU64>,
    pub(super) frame: u64,
    pub(super) next_revision: u64,
    pub(super) pooled_bytes: usize,
    pub(super) dropped_pooled: u64,
    pub(super) stats: SurfaceStats,

    pub(super) diffusion_blocks: u32,
}

impl Default for LayerSurfaces {
    fn default() -> Self {
        Self::new()
    }
}

impl LayerSurfaces {
    pub fn new() -> Self {
        Self {
            layers: BTreeMap::new(),
            pool: BTreeMap::new(),
            content_trim: BTreeMap::new(),
            checked_out: Vec::new(),
            pending: Default::default(),
            pending_bytes: 0,
            submitted: 0,
            completed: Arc::default(),
            frame: 0,
            next_revision: 1,
            pooled_bytes: 0,
            dropped_pooled: 0,
            stats: SurfaceStats::default(),
            diffusion_blocks: 0,
        }
    }

    pub fn begin_frame(&mut self, frame: u64) {
        self.frame = frame;
        self.stats = SurfaceStats::default();
        let completed = self.completed.load(Ordering::Acquire);
        while self.pending.front().is_some_and(|(serial, _)| *serial <= completed) {
            let (serial, tex) = self.pending.pop_front().unwrap();
            self.pending_bytes -= tex.bytes();
            self.recycle(serial, tex);
        }
        self.stats.live_surfaces = self.live_textures();
    }

    pub fn stats(&self) -> SurfaceStats {
        SurfaceStats {
            pending: self.pending.len(),
            pending_bytes: self.pending_bytes,
            retirement_submitted: self.submitted,
            retirement_completed: self.completed.load(Ordering::Acquire),
            ..self.stats
        }
    }

    pub fn stats_mut(&mut self) -> &mut SurfaceStats {
        &mut self.stats
    }

    pub fn diffusion_blocks(&self) -> u32 {
        self.diffusion_blocks
    }

    pub fn advance_diffusion_blocks(&mut self, blocks: u32) {
        self.diffusion_blocks = self.diffusion_blocks.saturating_add(blocks);
    }

    pub fn note_reused_layer(&mut self) {
        self.stats.reused_layers += 1;
    }

    pub fn note_alias_hit(&mut self) {
        self.stats.alias_hits += 1;
    }

    pub fn note_cpu_fallback(&mut self) {
        self.stats.cpu_fallbacks += 1;
    }

    pub(super) fn next_hash(&mut self) -> u64 {
        let value = self.next_revision;
        self.next_revision = self.next_revision.wrapping_add(1).max(1);
        value
    }

    pub fn acquire(
        &mut self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
        what: &'static str,
    ) -> Result<Rc<TexRef>, String> {
        if width == 0 || height == 0 {
            return Err("gpu.surface.zero_size".to_string());
        }
        let bytes = (width as usize) * (height as usize) * 4;
        if bytes > MAX_SURFACE_BYTES {
            return Err(format!("gpu.surface.too_large {width}x{height}"));
        }
        if let Some(list) = self.pool.get_mut(&(width, height)) {
            if let Some(tex) = list.pop() {
                self.pooled_bytes = self.pooled_bytes.saturating_sub(tex.bytes());
                self.stats.reused += 1;
                self.checked_out.push(Rc::clone(&tex));
                return Ok(tex);
            }
        }
        if self.live_bytes() + bytes > MAX_SURFACE_TOTAL_BYTES {
            self.drop_pool();
            if self.live_bytes() + bytes > MAX_SURFACE_TOTAL_BYTES {
                return Err(format!(
                    "gpu.surface.budget {width}x{height} (resident {}MB)",
                    self.live_bytes() / (1024 * 1024)
                ));
            }
        }
        let ctx_checked = ctx
            .check_dimensions(width, height, what)
            .map_err(|diag| diag.code.to_string())?;
        let _ = ctx_checked;
        let descriptor = wgpu::TextureDescriptor {
            texture_binding_view_dimension: None,
            label: Some(what),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TARGET_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::STORAGE_BINDING,
            view_formats: &[],
        };
        let texture = ctx
            .checked_oom(&format!("{what} {width}x{height}"), || {
                ctx.device.create_texture(&descriptor)
            })
            .map_err(|diag| diag.code.to_string())?;
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.stats.created += 1;
        let id = crate::wgpu::textures::allocate_texture_id();
        let tex = Rc::new(TexRef {
            id,
            width,
            height,
            texture,
            view,
        });
        self.checked_out.push(Rc::clone(&tex));
        Ok(tex)
    }

    pub fn end_frame(&mut self, live: &rustc_hash::FxHashSet<&LayerId>) {
        self.layers.retain(|id, state| {
            state.last_frame = self.frame;
            live.contains(id)
        });
        self.pool.retain(|_, list| !list.is_empty());
        self.stats.live_surfaces = self.live_textures();

        self.stats.live_bytes = self.live_bytes();
        self.stats.pooled = self.pool.values().map(Vec::len).sum();
        self.stats.pooled_bytes = self.pooled_bytes;
    }

    pub(crate) fn after_submit(&mut self, queue: &wgpu::Queue) {
        let serial = self.submitted + 1;
        let mut index = 0;
        while index < self.checked_out.len() {
            if Rc::strong_count(&self.checked_out[index]) != 1 {
                index += 1;
                continue;
            }
            let tex = self.checked_out.swap_remove(index);
            let bytes = tex.bytes();
            if bytes > POOL_MAX_TEXTURE_BYTES || self.pending_bytes + self.pooled_bytes + bytes > POOL_MAX_BYTES {
                continue;
            }
            self.pending_bytes += bytes;
            self.pending.push_back((serial, tex));
        }
        if self.pending.back().is_some_and(|(id, _)| *id == serial) {
            self.submitted = serial;
            let completed = Arc::clone(&self.completed);
            queue.on_submitted_work_done(move || {
                completed.fetch_max(serial, Ordering::Release);
            });
        }
    }

    pub(super) fn recycle(&mut self, serial: u64, tex: Rc<TexRef>) {
        if Rc::strong_count(&tex) != 1 {
            return;
        }
        let entry = self.pool.entry((tex.width, tex.height)).or_default();
        if entry.len() >= POOL_PER_SIZE {
            return;
        }
        self.pooled_bytes += tex.bytes();
        entry.push(tex);
        self.stats.released += 1;
        self.stats.last_recycled = serial;
    }

    pub(super) fn drop_pool(&mut self) {
        self.dropped_pooled += self.pool.values().map(|list| list.len() as u64).sum::<u64>();
        self.pool.clear();
        self.pooled_bytes = 0;
    }

    pub(super) fn live_textures(&self) -> usize {
        self.layers.values().filter(|state| state.content.is_some()).count()
    }

    pub fn live_bytes(&self) -> usize {
        self.layers
            .values()
            .map(|state| {
                let current = state.content.as_ref();
                let retry_bytes = state.retry_prefix.as_ref().map_or(0, |(_, _, saved)| {
                    if current.is_some_and(|c| c.tex.id == saved.tex.id) {
                        0
                    } else {
                        saved.tex.bytes()
                    }
                });
                current.map_or(0, |c| c.tex.bytes()) + retry_bytes
            })
            .sum()
    }

    pub fn total_bytes(&self) -> usize {
        self.live_bytes() + self.pooled_bytes + self.pending_bytes
    }

    pub fn dropped_pooled(&self) -> u64 {
        self.dropped_pooled
    }

    pub fn reset(&mut self) -> usize {
        let removed = self.layers.len();
        self.layers.clear();
        self.content_trim.clear();
        self.checked_out.clear();
        self.pending.clear();
        self.pending_bytes = 0;
        self.stats = SurfaceStats::default();
        self.drop_pool();
        removed
    }

    pub fn compose_uv(inner: [f32; 4], outer: [f32; 4]) -> [f32; 4] {
        [
            inner[0] + outer[0] * (inner[2] - inner[0]),
            inner[1] + outer[1] * (inner[3] - inner[1]),
            inner[0] + outer[2] * (inner[2] - inner[0]),
            inner[1] + outer[3] * (inner[3] - inner[1]),
        ]
    }

    pub fn bump_hash(&mut self) -> u64 {
        self.next_hash()
    }
}
