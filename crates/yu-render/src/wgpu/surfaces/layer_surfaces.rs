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
        while self
            .pending
            .front()
            .is_some_and(|(serial, _)| *serial <= completed)
        {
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

    pub fn content(&self, id: &LayerId) -> Option<&Content> {
        self.layers.get(id).and_then(|state| state.content.as_ref())
    }

    pub fn materialized_layers(&self) -> Vec<(LayerId, Rc<TexRef>)> {
        self.layers
            .iter()
            .filter_map(|(id, state)| {
                state
                    .content
                    .as_ref()
                    .map(|content| (id.clone(), Rc::clone(&content.tex)))
            })
            .collect()
    }

    pub fn materialized_layer_logical(&self) -> Vec<(LayerId, u32, u32)> {
        self.layers
            .iter()
            .filter_map(|(id, state)| {
                state
                    .content
                    .as_ref()
                    .map(|content| (id.clone(), content.width, content.height))
            })
            .collect()
    }

    pub fn live_texture_ids(&self, out: &mut BTreeSet<u64>) {
        self.visit_textures(&mut |id, _| {
            out.insert(id);
        });
    }

    pub(crate) fn owned_count(&self) -> usize {
        self.checked_out.len() + self.pending.len() + self.stats.pooled
    }

    pub(crate) fn visit_textures(&self, visit: &mut impl FnMut(u64, usize)) {
        for state in self.layers.values() {
            for content in state
                .content
                .iter()
                .chain(&state.raw)
                .chain(state.retry_prefix.iter().map(|(_, _, saved)| saved))
            {
                visit(content.tex.id, content.tex.bytes());
            }
        }
        for tex in self
            .pool
            .values()
            .flatten()
            .chain(&self.checked_out)
            .chain(self.pending.iter().map(|(_, tex)| tex))
        {
            visit(tex.id, tex.bytes());
        }
    }

    pub fn prepare_image_suffix(&mut self, id: &LayerId, prefix: u64) -> Option<(usize, Content)> {
        let state = self.layers.get_mut(id)?;
        if state.applied.last().is_some_and(|&(seq, _)| seq == prefix) {
            let content = state.raw.as_ref().or(state.content.as_ref())?.clone();
            let len = state.applied.len();
            state.retry_prefix = Some((prefix, len, content.clone()));
            return Some((len, content));
        }
        let (saved_prefix, len, content) = state.retry_prefix.as_ref()?;
        if *saved_prefix != prefix || state.applied.get(len - 1)?.0 != prefix {
            return None;
        }
        let (len, content) = (*len, content.clone());
        state.applied.truncate(len);
        state.content = Some(content.clone());
        state.raw = None;
        state.text_rev = 0;
        state.text_sig = 0;
        state.raw_hash = 0;
        Some((len, content))
    }

    pub fn retain_failed_image_prefixes(&mut self, failed: &BTreeSet<Vec<u8>>) {
        for (id, state) in &mut self.layers {
            if !failed.contains(id.as_bytes()) {
                state.retry_prefix = None;
            }
        }
    }

    pub fn last_applied_seq(&self, id: &LayerId) -> Option<u64> {
        self.layers.get(id)?.applied.last().map(|(seq, _)| *seq)
    }

    pub fn applied_content_before(
        &self,
        id: &LayerId,
        base: u64,
        consumer_seq: u64,
    ) -> Option<&Content> {
        let state = self.layers.get(id)?;
        if state.base != base || state.raw.is_some() {
            return None;
        }
        let (last_seq, _) = *state.applied.last()?;
        if last_seq >= consumer_seq {
            return None;
        }
        state.content.as_ref()
    }

    pub fn has_state(&self, id: &LayerId) -> bool {
        self.layers
            .get(id)
            .is_some_and(|state| !state.applied.is_empty() || state.content.is_some())
    }

    pub fn sync_base(&mut self, id: &LayerId, base: u64) -> bool {
        let state = self.layers.entry(id.clone()).or_default();
        if state.base == base {
            return false;
        }
        state.base = base;
        state.clear();
        true
    }

    pub fn applied_at(&self, id: &LayerId, index: usize) -> Option<(u64, u64)> {
        self.layers.get(id)?.applied.get(index).copied()
    }

    pub fn clear_content(&mut self, id: &LayerId) {
        if let Some(state) = self.layers.get_mut(id) {
            state.content = None;
            state.raw = None;
            state.text_rev = 0;
            state.text_sig = 0;
            state.raw_hash = 0;
        }
    }

    pub fn applied_len(&self, id: &LayerId) -> usize {
        self.layers.get(id).map_or(0, |state| state.applied.len())
    }

    pub fn truncate_applied(&mut self, id: &LayerId, index: usize) {
        if let Some(state) = self.layers.get_mut(id) {
            state.applied.truncate(index);
        }
    }

    pub fn push_applied(&mut self, id: &LayerId, entry: (u64, u64)) {
        let state = self.layers.entry(id.clone()).or_default();
        state.applied.push(entry);
    }

    pub fn set_content(&mut self, id: &LayerId, content: Content) {
        let state = self.layers.entry(id.clone()).or_default();
        state.content = Some(content);

        state.text_rev = 0;
        state.text_sig = 0;
        state.raw_hash = 0;
        state.raw = None;
    }

    pub fn set_text_content(&mut self, id: &LayerId, content: Content, raw: Content) {
        let state = self.layers.entry(id.clone()).or_default();
        state.content = Some(content);
        state.raw = Some(raw);
    }

    pub fn set_sampled(&mut self, id: &LayerId, content: Content) {
        let state = self.layers.entry(id.clone()).or_default();
        state.content = Some(content);
        state.raw = None;
    }

    pub fn text_state(&self, id: &LayerId) -> (u64, u64, u64) {
        self.layers
            .get(id)
            .map(|state| (state.text_rev, state.text_sig, state.raw_hash))
            .unwrap_or((0, 0, 0))
    }

    pub fn note_text_baked(&mut self, id: &LayerId, rev: u64, sig: u64, raw_hash: u64) {
        let state = self.layers.entry(id.clone()).or_default();
        state.text_rev = rev;
        state.text_sig = sig;
        state.raw_hash = raw_hash;
    }

    pub fn set_raw(&mut self, id: &LayerId, content: Content) {
        let state = self.layers.entry(id.clone()).or_default();
        state.raw = Some(content);
    }

    pub fn raw_identity(&self, id: &LayerId) -> Option<u64> {
        let state = self.layers.get(id)?;
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        fnv_mix(&mut hash, state.base);
        for (seq, sig) in &state.applied {
            fnv_mix(&mut hash, *seq);
            fnv_mix(&mut hash, *sig);
        }
        Some(hash)
    }

    pub fn raw_content(&self, id: &LayerId) -> Option<Content> {
        self.layers.get(id).and_then(|state| state.raw.clone())
    }

    pub fn content_trim_bounds(
        &self,
        key: (u64, u64, i64),
    ) -> Option<Option<(i64, i64, i64, i64)>> {
        self.content_trim.get(&key).copied()
    }

    pub fn set_content_trim_bounds(
        &mut self,
        key: (u64, u64, i64),
        bounds: Option<(i64, i64, i64, i64)>,
    ) {
        if self.content_trim.len() >= 256 && !self.content_trim.contains_key(&key) {
            self.content_trim.clear();
        }
        self.content_trim.insert(key, bounds);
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
            if bytes > POOL_MAX_TEXTURE_BYTES
                || self.pending_bytes + self.pooled_bytes + bytes > POOL_MAX_BYTES
            {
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
        self.dropped_pooled += self
            .pool
            .values()
            .map(|list| list.len() as u64)
            .sum::<u64>();
        self.pool.clear();
        self.pooled_bytes = 0;
    }

    pub(super) fn live_textures(&self) -> usize {
        self.layers
            .values()
            .filter(|state| state.content.is_some())
            .count()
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
