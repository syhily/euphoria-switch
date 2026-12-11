use std::collections::{BTreeMap, BTreeSet};
use std::ops::{Deref, DerefMut};
use std::rc::Rc;

use yu_gfx::{LayerId, TextureRef};

use crate::wgpu::device::GpuContext;
use crate::wgpu::pipelines::TARGET_FORMAT;
use crate::wgpu::textures::RenderTarget;

#[derive(Clone)]
pub struct TexRef {
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
}

impl TexRef {
    pub fn from_target(target: &RenderTarget) -> Self {
        Self {
            id: target.id,
            width: target.width,
            height: target.height,
            texture: target.texture.clone(),
            view: target.view.clone(),
        }
    }

    pub fn bytes(&self) -> usize {
        (self.width as usize) * (self.height as usize) * 4
    }
}

#[derive(Clone)]
pub struct Content {
    pub tex: Rc<TexRef>,
   
    pub uv: [f32; 4],
   
    pub width: u32,
    pub height: u32,
   
    pub bilinear: bool,
   
   
   
   
    pub display: Option<(f64, f64)>,
   
    pub hash: u64,
}

impl Content {
    pub fn identity(tex: Rc<TexRef>, hash: u64) -> Self {
        let (width, height) = (tex.width, tex.height);
        Self {
            tex,
            uv: [0.0, 0.0, 1.0, 1.0],
            width,
            height,
            bilinear: false,
            display: None,
            hash,
        }
    }

   
    pub fn is_identity(&self) -> bool {
        self.uv == [0.0, 0.0, 1.0, 1.0]
            && self.width == self.tex.width
            && self.height == self.tex.height
    }
}

#[derive(Default)]
struct LayerState {
   
    base: u64,
   
    applied: Vec<(u64, u64)>,
   
    retry_prefix: Option<(u64, usize, Content)>,
   
    content: Option<Content>,
   
   
    text_rev: u64,
   
    text_sig: u64,
   
    raw_hash: u64,
   
    raw: Option<Content>,
   
    last_frame: u64,
}

impl LayerState {
    fn clear(&mut self) {
        self.applied.clear();
        self.retry_prefix = None;
        self.content = None;
        self.text_rev = 0;
        self.text_sig = 0;
        self.raw_hash = 0;
        self.raw = None;
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SurfaceStats {
   
    pub created: u64,
   
    pub reused: u64,
   
    pub released: u64,
   
    pub snapshot_deduped: u64,
   
    pub snapshots_deferred: u64,
   
    pub dead_writes: u64,
   
    pub transitions_elided: u64,
   
    pub surface_passes: u64,
   
    pub merge_pixels: u64,
    pub merge_patch_draws: u64,
   
    pub blits: u64,
   
    pub reused_layers: u64,
   
    pub materialized: u64,
   
    pub cpu_fallbacks: u64,
   
    pub live_surfaces: usize,
    pub live_bytes: usize,
   
    pub pooled: usize,
    pub pooled_bytes: usize,
   
    pub alias_hits: u64,
}

const POOL_PER_SIZE: usize = 4;

const POOL_MAX_TEXTURE_BYTES: usize = 24 * 1024 * 1024;

const POOL_MAX_BYTES: usize = 64 * 1024 * 1024;

const MAX_SURFACE_BYTES: usize = 128 * 1024 * 1024;

const MAX_SURFACE_TOTAL_BYTES: usize = 2 * 1024 * 1024 * 1024;

pub struct LayerSurfaces {
    layers: BTreeMap<LayerId, LayerState>,
    pool: BTreeMap<(u32, u32), Vec<Rc<TexRef>>>,
   
   
   
   
   
    content_trim: BTreeMap<(u64, u64, i64), Option<(i64, i64, i64, i64)>>,
   
   
   
   
   
   
   
    owned_textures: rustc_hash::FxHashSet<u64>,
    frame: u64,
    next_revision: u64,
    pooled_bytes: usize,
    dropped_pooled: u64,
    stats: SurfaceStats,
   
   
   
    diffusion_blocks: u32,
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
            owned_textures: rustc_hash::FxHashSet::default(),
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
        self.stats.live_surfaces = self.live_textures();
    }

    pub fn stats(&self) -> SurfaceStats {
        self.stats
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

    fn next_hash(&mut self) -> u64 {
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

   
   
   
   
   
   
    pub fn live_texture_ids(&self, out: &mut std::collections::BTreeSet<u64>) {
        for state in self.layers.values() {
            if let Some(content) = &state.content {
                out.insert(content.tex.id);
            }
            if let Some(raw) = &state.raw {
                out.insert(raw.tex.id);
            }
            if let Some((_, _, saved)) = &state.retry_prefix {
                out.insert(saved.tex.id);
            }
        }
       
       
       
        for tex in self.pool.values().flatten() {
            out.insert(tex.id);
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
        let (old, old_raw) = {
            let state = self.layers.entry(id.clone()).or_default();
           
           
            (state.content.replace(content), state.raw.take())
        };
       
       
       
        for tex in old.into_iter().chain(old_raw).map(|c| c.tex) {
            self.release(tex);
        }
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
                self.owned_textures.insert(tex.id);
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
        self.owned_textures.insert(id);
        Ok(Rc::new(TexRef {
            id,
            width,
            height,
            texture,
            view,
        }))
    }

   
   
   
    pub fn end_frame(&mut self, live: &rustc_hash::FxHashSet<&LayerId>) {
        self.layers.retain(|id, state| {
            state.last_frame = self.frame;
            live.contains(id)
        });
        self.trim_pool();
        self.stats.live_surfaces = self.live_textures();
       
       
        self.stats.live_bytes = self.live_bytes();
        self.stats.pooled = self.pool.values().map(Vec::len).sum();
        self.stats.pooled_bytes = self.pooled_bytes;
    }

   
   
   
   
   
    pub fn release(&mut self, tex: Rc<TexRef>) {
        if !self.owned_textures.contains(&tex.id) {
            return;
        }
        if Rc::strong_count(&tex) > 1 {
            return;
        }
        let bytes = tex.bytes();
        if bytes > POOL_MAX_BYTES || bytes > POOL_MAX_TEXTURE_BYTES {
            return;
        }
        let entry = self.pool.entry((tex.width, tex.height)).or_default();
        if entry.len() >= POOL_PER_SIZE {
            return;
        }
        entry.push(tex);
        self.pooled_bytes += bytes;
        self.stats.released += 1;
    }

    fn trim_pool(&mut self) {
        while self.pooled_bytes > POOL_MAX_BYTES {
            let key = match self.pool.keys().next().copied() {
                Some(key) => key,
                None => break,
            };
            let mut empty = false;
            if let Some(list) = self.pool.get_mut(&key) {
                match list.pop() {
                    Some(tex) => {
                        self.pooled_bytes = self.pooled_bytes.saturating_sub(tex.bytes());
                        self.dropped_pooled += 1;
                    }
                    None => empty = true,
                }
            }
            if empty {
                self.pool.remove(&key);
            }
        }
        self.pool.retain(|_, list| !list.is_empty());
    }

    fn drop_pool(&mut self) {
        self.dropped_pooled += self
            .pool
            .values()
            .map(|list| list.len() as u64)
            .sum::<u64>();
        self.pool.clear();
        self.pooled_bytes = 0;
    }

    fn live_textures(&self) -> usize {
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
        self.live_bytes() + self.pooled_bytes
    }

   
    pub fn dropped_pooled(&self) -> u64 {
        self.dropped_pooled
    }

   
    pub fn reset(&mut self) -> usize {
        let removed = self.layers.len();
        self.layers.clear();
        self.content_trim.clear();
        self.owned_textures.clear();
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

#[derive(Clone, Default)]
pub(crate) struct Contents {
    map: BTreeMap<LayerId, Content>,
    bases: BTreeMap<LayerId, TextureRef>,
}

impl Contents {
    pub fn new() -> Self {
        Self::default()
    }

   
    pub fn set_base(&mut self, id: &LayerId, base: TextureRef) {
        self.bases.insert(id.clone(), base);
    }

   
    pub fn base_matches(&self, id: &LayerId, base: Option<&TextureRef>) -> bool {
        match base {
            Some(base) => self.bases.get(id).is_none_or(|known| known == base),
            None => true,
        }
    }

   
   
   
   
    pub fn for_layer(&self, id: &LayerId, texture: &TextureRef) -> Option<&Content> {
        if !self.base_matches(id, Some(texture)) {
            return None;
        }
        self.map.get(id)
    }
}

impl Deref for Contents {
    type Target = BTreeMap<LayerId, Content>;

    fn deref(&self) -> &Self::Target {
        &self.map
    }
}

impl DerefMut for Contents {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.map
    }
}

fn fnv_mix(hash: &mut u64, value: u64) {
    *hash ^= value;
    *hash = hash.wrapping_mul(0x100_0000_01b3);
}
