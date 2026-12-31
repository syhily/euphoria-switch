use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use yu_diag::Diag;
use yu_gfx::LayerId;

use crate::core::report::code_diag;
use crate::core::report::detail_diag;
use crate::wgpu::device::GpuContext;
use crate::wgpu::pipelines::TARGET_FORMAT;
use crate::wgpu::surfaces::MAX_SURFACE_BYTES;
use crate::wgpu::surfaces::POOL_MAX_BYTES;
use crate::wgpu::surfaces::POOL_MAX_TEXTURE_BYTES;
use crate::wgpu::surfaces::POOL_PER_SIZE;
use crate::wgpu::surfaces::SurfaceStats;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::surfaces::layers::LayerSurfaces;

impl LayerSurfaces {
    pub(crate) fn acquire(
        &mut self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
        what: &'static str,
    ) -> Result<Rc<TexRef>, Diag> {
        if width == 0 || height == 0 {
            return Err(code_diag("gpu.surface.zero_size"));
        }
        let bytes = (width as usize) * (height as usize) * 4;
        if bytes > MAX_SURFACE_BYTES {
            return Err(detail_diag("gpu.surface.too_large", format!("{width}x{height}")));
        }
        if let Some(list) = self.pool.get_mut(&(width, height))
            && let Some(tex) = list.pop()
        {
            self.pooled_bytes = self.pooled_bytes.saturating_sub(tex.bytes());
            self.stats.reused += 1;
            self.checked_out.push(Rc::clone(&tex));
            return Ok(tex);
        }
        let total = self.budget();
        if self.live_bytes() + bytes > total {
            self.reclaim();
            if self.live_bytes() + bytes > total {
                return Err(detail_diag(
                    "gpu.surface.budget",
                    format!(
                        "{width}x{height} (resident {}MB of {}MB)",
                        self.live_bytes() / (1024 * 1024),
                        total / (1024 * 1024)
                    ),
                ));
            }
        }
        ctx.check_dimensions(width, height, what)?;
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
        let texture = ctx.checked_oom(&format!("{what} {width}x{height}"), || {
            ctx.device.create_texture(&descriptor)
        })?;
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
    pub(crate) fn end_frame(&mut self, live: &rustc_hash::FxHashSet<&LayerId>) {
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
    pub(crate) fn recycle(&mut self, serial: u64, tex: Rc<TexRef>) {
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
    pub(crate) fn drop_pool(&mut self) {
        self.pool.clear();
        self.pooled_bytes = 0;
    }
    pub(crate) fn reclaim(&mut self) {
        self.drop_pool();
        self.recycle_completed();
    }
    pub(crate) fn recycle_completed(&mut self) {
        let completed = self.completed.load(Ordering::Acquire);
        let limit = self.pending.len();
        for _ in 0..limit {
            let Some((serial, tex)) = self.pending.front() else {
                break;
            };
            if *serial > completed {
                break;
            }
            let serial = *serial;
            if Rc::strong_count(tex) != 1 {
                self.pending.rotate_left(1);
                continue;
            }
            let (_, tex) = self.pending.pop_front().expect("front checked above");
            self.pending_bytes -= tex.bytes();
            self.recycle(serial, tex);
        }
    }
    pub(crate) fn live_bytes(&self) -> usize {
        let mut seen = Vec::with_capacity(self.checked_out.len() + self.pending.len() + self.layers.len());
        for tex in self
            .layers
            .values()
            .filter_map(|state| state.content.as_ref().map(|content| &content.tex))
            .chain(self.checked_out.iter())
            .chain(self.pending.iter().map(|(_, tex)| tex))
        {
            seen.push((tex.id, tex.bytes()));
        }
        seen.sort_unstable_by_key(|(id, _)| *id);
        seen.dedup_by_key(|(id, _)| *id);
        seen.into_iter().map(|(_, bytes)| bytes).sum()
    }
    pub(crate) fn resident_bytes(&self) -> usize {
        self.live_bytes() + self.pooled_bytes
    }
    pub(crate) fn set_budget(&mut self, bytes: Option<usize>) {
        self.budget = bytes;
    }
    fn budget(&self) -> usize {
        self.budget
            .unwrap_or_else(|| crate::wgpu::textures::total_budget(crate::wgpu::surfaces::MAX_SURFACE_TOTAL_BYTES))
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
}
