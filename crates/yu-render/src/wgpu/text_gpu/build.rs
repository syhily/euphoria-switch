use std::rc::Rc;

use yu_gfx::LayerId;

use super::Entry;
use super::GpuDraw;
use super::TEXT_GPU_BUDGET_BYTES;
use super::TEXT_GPU_MAX_ENTRIES;
use super::TextGpuJob;
use super::TextGpuRenderer;
use crate::wgpu::BTreeMap;
use crate::wgpu::device::GpuContext;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::text_gpu::GlyphKeyCache;
use crate::wgpu::text_gpu::TextJobSlot;

impl TextGpuRenderer {
    #[allow(clippy::too_many_arguments)]
    pub fn build(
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
}
