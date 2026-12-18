use super::*;

impl WgpuRenderer {
    #[must_use]
    pub fn screen_target(&self) -> Option<(u64, u32, u32, &wgpu::Texture)> {
        let target = self.targets.screen()?;
        Some((target.id, target.width, target.height, &target.texture))
    }

    pub fn read_snapshot(&mut self, id: CopyId) -> Option<Surface> {
        let (width, height, texture) = {
            let target = self.targets.snapshot(id)?;
            (target.width, target.height, target.texture.clone())
        };
        let encoder = self
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu read snapshot"),
            });
        let surface = self
            .snapshot_readback
            .read_now(&self.ctx, &texture, width, height, encoder)
            .ok()?;
        Some(surface)
    }

    pub fn read_screen_now(&mut self) -> Result<Surface, Diag> {
        let (width, height, texture) = {
            let target = self.targets.screen().ok_or_else(|| {
                Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                    .with_detail("no screen target to read")
            })?;
            (target.width, target.height, target.texture.clone())
        };
        let encoder = self
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu read screen now"),
            });
        let surface = self
            .readback
            .read_now(&self.ctx, &texture, width, height, encoder)?;
        Ok(surface)
    }

    pub fn materialized_layer_sizes(&self) -> Vec<(String, u32, u32)> {
        self.surfaces
            .materialized_layer_logical()
            .into_iter()
            .map(|(id, w, h)| (id.display(), w, h))
            .collect()
    }

    pub fn resource_snapshot(&self) -> String {
        let s = self.surfaces.stats();
        let (composites, offscreen, snapshots) = self.targets.resource_counts();
        let atlas = self
            .text_gpu
            .as_ref()
            .map_or_else(|| "-".to_string(), |text| text.atlas_stats());
        let (pf_hits, _, pf_errors, pf_bytes, pf_pending) = self.textures.prefetch_stats();
        format!(
            "created={} reused={} released={} mat={} passes={} blits={} dd={} dfr={} \
             dsw={} tel={} live={}/{}MB pooled={}/{}MB comps={} off={} snap={} \
             bg={} atlas={} pf={}h/{}e/{}MB/{}p vram={}MB",
            s.created,
            s.reused,
            s.released,
            s.materialized,
            s.surface_passes,
            s.blits,
            s.snapshot_deduped,
            s.snapshots_deferred,
            s.dead_writes,
            s.transitions_elided,
            s.live_surfaces,
            s.live_bytes / (1024 * 1024),
            s.pooled,
            s.pooled_bytes / (1024 * 1024),
            composites,
            offscreen,
            snapshots,
            self.pipelines.bind_group_count(),
            atlas,
            pf_hits,
            pf_errors,
            pf_bytes / (1024 * 1024),
            pf_pending,
            self.target_bytes() / (1024 * 1024),
        )
    }

    pub fn bind_group_count(&self) -> usize {
        self.pipelines.bind_group_count()
    }

    pub fn dump_layers(
        &mut self,
        filter: &str,
        mut emit: impl FnMut(&str, &Surface),
    ) -> Result<usize, Diag> {
        let items = self.surfaces.materialized_layers();
        let mut written = 0usize;
        for (id, tex) in items {
            let name = id.display();
            if !filter.is_empty() && !name.contains(filter) {
                continue;
            }
            let encoder = self
                .ctx
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("yu-backend-wgpu dump layer"),
                });
            let surface =
                self.readback
                    .read_now(&self.ctx, &tex.texture, tex.width, tex.height, encoder)?;
            emit(&name, &surface);
            written += 1;
        }

        let snaps: Vec<(u64, Rc<crate::wgpu::surfaces::TexRef>)> = self
            .targets
            .snapshot_refs()
            .into_iter()
            .map(|(id, tex)| (id.0, tex))
            .collect();
        for (copy_id, tex) in snaps {
            let encoder = self
                .ctx
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("yu-backend-wgpu dump snapshot"),
                });
            let surface =
                self.readback
                    .read_now(&self.ctx, &tex.texture, tex.width, tex.height, encoder)?;
            emit(&format!("snap{copy_id}"), &surface);
            written += 1;
        }
        Ok(written)
    }

    pub(crate) fn upload_vertices(&mut self, bytes: &[u8]) -> Result<(), Diag> {
        let needed = bytes.len() as u64;
        let recreate = self
            .vertex_buffer
            .as_ref()
            .is_none_or(|slot| slot.capacity < needed);
        if recreate {
            let capacity = needed.next_power_of_two().max(64 * 1024);
            let buffer = self
                .ctx
                .checked_oom(&format!("vertex buffer {capacity}B"), || {
                    self.ctx.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("yu-backend-wgpu vertices"),
                        size: capacity,
                        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    })
                })?;
            self.vertex_buffer = Some(VertexBufferSlot { buffer, capacity });
        }
        let slot = self
            .vertex_buffer
            .as_ref()
            .expect("vertex buffer created above");
        self.ctx.queue.write_buffer(&slot.buffer, 0, bytes);
        Ok(())
    }
}
