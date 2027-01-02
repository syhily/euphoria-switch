use std::sync::Arc;
use std::sync::atomic::Ordering;

use yu_diag::Diag;
use yu_gfx::HoldKind;
use yu_gfx::LayerId;

use crate::core::report::code_diag;
use crate::core::report::detail_diag;
use crate::wgpu::device::GpuContext;
use crate::wgpu::pipelines::TARGET_FORMAT;
use crate::wgpu::surfaces::GpuPixels;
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
    ) -> Result<GpuPixels, Diag> {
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
            let tex = GpuPixels::new_as(tex, HoldKind::LiveSurface);
            self.checked_out.push(tex.share_as(HoldKind::LiveSurface));
            self.note_live();
            return Ok(tex);
        }
        let total = self.budget();
        if self.resident_bytes() + bytes > total {
            self.trim_pool(total.saturating_sub(bytes));
            if self.resident_bytes() + bytes > total {
                return Err(detail_diag(
                    "gpu.surface.budget",
                    format!(
                        "{width}x{height} (resident {}MB of {}MB)",
                        self.resident_bytes() / (1024 * 1024),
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
        let tex = GpuPixels::new_as(
            TexRef {
                id,
                width,
                height,
                texture,
                view,
            },
            HoldKind::LiveSurface,
        );
        self.checked_out.push(tex.share_as(HoldKind::LiveSurface));
        self.note_live();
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
            if self.checked_out[index].strong_count() != 1 {
                index += 1;
                continue;
            }
            let tex = self
                .checked_out
                .swap_remove(index)
                .take_exclusive()
                .expect("sole checked-out texture owner");
            let bytes = tex.bytes();
            if bytes > POOL_MAX_TEXTURE_BYTES || self.pending_bytes + self.pooled_bytes + bytes > POOL_MAX_BYTES {
                self.retired.push(tex.id);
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
    fn recycle(&mut self, serial: u64, tex: TexRef) {
        if self.resident_bytes() + tex.bytes() > self.budget() {
            self.retired.push(tex.id);
            return;
        }
        let entry = self.pool.entry((tex.width, tex.height)).or_default();
        if entry.len() >= POOL_PER_SIZE {
            self.retired.push(tex.id);
            return;
        }
        self.pooled_bytes += tex.bytes();
        entry.push(tex);
        self.stats.released += 1;
        self.stats.last_recycled = serial;
    }

    fn trim_pool(&mut self, resident_below: usize) {
        while self.resident_bytes() > resident_below {
            let Some(list) = self
                .pool
                .values_mut()
                .max_by_key(|list| list.first().map_or(0, TexRef::bytes))
            else {
                break;
            };
            let Some(tex) = list.pop() else {
                break;
            };
            self.pooled_bytes = self.pooled_bytes.saturating_sub(tex.bytes());
            self.retired.push(tex.id);
        }
    }
    pub(crate) fn drop_pool(&mut self) {
        self.retired.extend(self.pool.values().flatten().map(|tex| tex.id));
        self.pool.clear();
        self.pooled_bytes = 0;
    }
    pub(crate) fn recycle_completed(&mut self) {
        let completed = self.completed.load(Ordering::Acquire);
        while let Some((serial, tex)) = self.pending.pop_front_if(|(serial, _)| *serial <= completed) {
            self.pending_bytes -= tex.bytes();
            self.recycle(serial, tex);
        }
    }
    pub(crate) fn take_retired(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.retired)
    }
    pub(crate) fn peak_live(&self) -> usize {
        self.peak_live
    }
    pub(super) fn note_live(&mut self) {
        let live = self.checked_out.len() + self.pending.len();
        if live > self.peak_live {
            self.peak_live = live;
        }
    }
    pub(crate) fn idle_ids(&self, out: &mut std::collections::BTreeSet<u64>) {
        out.extend(self.pending.iter().map(|(_, tex)| tex.id));
        out.extend(self.pool.values().flatten().map(|tex| tex.id));
    }

    pub(crate) fn idle_pool(&self) -> (usize, usize) {
        let mut count = self.pending.len();
        let mut bytes = self.pending.iter().map(|(_, tex)| tex.bytes()).sum::<usize>();
        for list in self.pool.values() {
            count += list.len();
            bytes = bytes.saturating_add(list.iter().map(|tex| tex.bytes()).sum::<usize>());
        }
        (count, bytes)
    }

    pub(crate) fn live_bytes(&self) -> usize {
        self.checked_out.iter().map(|tex| tex.bytes()).sum::<usize>() + self.pending_bytes
    }
    pub(crate) fn resident_bytes(&self) -> usize {
        self.live_bytes() + self.pooled_bytes
    }
    pub(crate) fn set_budget(&mut self, bytes: Option<usize>) {
        self.budget = bytes;
    }
    pub(crate) fn budget(&self) -> usize {
        self.budget
            .unwrap_or_else(|| crate::wgpu::textures::total_budget(crate::wgpu::surfaces::MAX_SURFACE_TOTAL_BYTES))
    }
    pub fn reset(&mut self) -> usize {
        let removed = self.layers.len();
        self.layers.clear();
        self.content_trim.clear();
        self.retired.extend(self.checked_out.iter().map(|tex| tex.id));
        self.retired.extend(self.pending.iter().map(|(_, tex)| tex.id));
        self.checked_out.clear();
        self.pending.clear();
        self.pending_bytes = 0;
        self.stats = SurfaceStats::default();
        self.drop_pool();
        self.peak_live = 0;
        removed
    }
}
