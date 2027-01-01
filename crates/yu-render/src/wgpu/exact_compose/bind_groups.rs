use crate::wgpu::exact_compose::ExactComposer;
use crate::wgpu::exact_compose::scratch::SEQUENCE_SCRATCH_BIT;

pub(crate) const MAX_CACHED_BIND_GROUPS: usize = 256;

pub(crate) struct CachedBindGroup {
    pub(crate) group: wgpu::BindGroup,
    pub(crate) last_use: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct BindGroupKey {
    pub(crate) dst_id: u64,
    pub(crate) scratch_id: u64,
    pub(crate) src_id: u64,
    pub(crate) mask_id: u64,
}

impl ExactComposer {
    pub(crate) fn forget_textures(&self, ids: &[u64]) {
        if ids.is_empty() {
            return;
        }
        let mut retired = ids.to_vec();
        retired.sort_unstable();
        let gone = |id: &u64| retired.binary_search(id).is_ok();
        self.bind_groups
            .borrow_mut()
            .retain(|key, _| ![key.dst_id, key.src_id, key.mask_id].iter().any(gone));
    }

    pub(crate) fn clear_bind_groups(&self) {
        self.bind_groups.borrow_mut().clear();
    }

    pub(crate) fn audit_groups(&self, live: &std::collections::BTreeSet<u64>) -> Vec<(u64, &'static str)> {
        let mut offenders = Vec::new();
        for key in self.bind_groups.borrow().keys() {
            for id in [key.dst_id, key.src_id, key.mask_id] {
                if id & SEQUENCE_SCRATCH_BIT != 0 {
                    continue;
                }
                if id != 0 && !live.contains(&id) {
                    offenders.push((id, "exact_compose"));
                }
            }
        }
        offenders
    }

    pub(crate) fn evict_bind_groups(&self) {
        let mut groups = self.bind_groups.borrow_mut();
        if groups.len() <= MAX_CACHED_BIND_GROUPS {
            return;
        }
        let now = self.clock.get();
        let keep = MAX_CACHED_BIND_GROUPS / 2;
        groups.retain(|_, entry| now.saturating_sub(entry.last_use) < 8);
        if groups.len() > keep {
            let mut aged: Vec<(u64, BindGroupKey)> = groups.iter().map(|(k, v)| (v.last_use, *k)).collect();
            aged.sort_unstable();
            let excess = groups.len() - keep;
            for (_, k) in aged.into_iter().take(excess) {
                groups.remove(&k);
            }
        }
    }

    pub(crate) fn get_bind_group(&self, key: BindGroupKey, views: [&wgpu::TextureView; 4]) -> wgpu::BindGroup {
        let now = self.clock.get();
        if let Some(entry) = self.bind_groups.borrow_mut().get_mut(&key) {
            entry.last_use = now;
            return entry.group.clone();
        }
        let [scratch_view, src_view, mask_view, dst_view] = views;
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("yu-backend-wgpu exact composite bind group"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(scratch_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(src_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(mask_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.uniform_buf,
                        offset: 0,
                        size: wgpu::BufferSize::new(96),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&self.tbl_views[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&self.tbl_views[1]),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&self.tbl_views[2]),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(&self.tbl_views[3]),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::TextureView(dst_view),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: self.prefixes.borrow().as_entire_binding(),
                },
            ],
        });
        self.bind_groups.borrow_mut().insert(
            key,
            CachedBindGroup {
                group: group.clone(),
                last_use: now,
            },
        );
        group
    }
}
