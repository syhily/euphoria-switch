use std::rc::Rc;

use yu_diag::Diag;
use yu_gfx::CopyId;

use crate::wgpu::Surface;
use crate::wgpu::VertexBufferSlot;
use crate::wgpu::WgpuRenderer;

impl WgpuRenderer {
    #[must_use]
    pub fn screen_target(&self) -> Option<(u64, u32, u32, &wgpu::Texture)> {
        let target = self.gpu.targets.screen()?;
        Some((target.id, target.width, target.height, &target.texture))
    }

    pub fn read_snapshot(&mut self, id: CopyId) -> Option<Surface> {
        let (width, height, texture) = {
            let target = self.gpu.targets.snapshot(id)?;
            (target.width, target.height, target.texture.clone())
        };
        let encoder = self
            .gpu
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu read snapshot"),
            });
        let surface = self
            .snapshot_readback
            .read_now(&self.gpu.ctx, &texture, width, height, encoder)
            .ok()?;
        Some(surface)
    }

    pub fn dump_layers(&mut self, filter: &str, mut emit: impl FnMut(&str, &Surface)) -> Result<usize, Diag> {
        let items = self.gpu.surfaces.materialized_layers();
        let mut written = 0usize;
        for (id, tex) in items {
            let name = id.display();
            if !filter.is_empty() && !name.contains(filter) {
                continue;
            }
            let encoder = self
                .gpu
                .ctx
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("yu-backend-wgpu dump layer"),
                });
            let surface = self
                .readback
                .read_now(&self.gpu.ctx, &tex.texture, tex.width, tex.height, encoder)?;
            emit(&name, &surface);
            written += 1;
        }

        let snaps: Vec<(u64, Rc<crate::wgpu::surfaces::TexRef>)> = self
            .gpu
            .targets
            .snapshot_refs()
            .into_iter()
            .map(|(id, tex)| (id.0, tex))
            .collect();
        for (copy_id, tex) in snaps {
            let encoder = self
                .gpu
                .ctx
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("yu-backend-wgpu dump snapshot"),
                });
            let surface = self
                .readback
                .read_now(&self.gpu.ctx, &tex.texture, tex.width, tex.height, encoder)?;
            emit(&format!("snap{copy_id}"), &surface);
            written += 1;
        }
        Ok(written)
    }

    pub(crate) fn upload_vertices(&mut self, bytes: &[u8]) -> Result<(), Diag> {
        let needed = bytes.len() as u64;
        let recreate = self.vertex_buffer.as_ref().is_none_or(|slot| slot.capacity < needed);
        if recreate {
            let capacity = needed.next_power_of_two().max(64 * 1024);
            let buffer = self.gpu.ctx.checked_oom(&format!("vertex buffer {capacity}B"), || {
                self.gpu.ctx.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("yu-backend-wgpu vertices"),
                    size: capacity,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            })?;
            self.vertex_buffer = Some(VertexBufferSlot { buffer, capacity });
        }
        let slot = self.vertex_buffer.as_ref().expect("vertex buffer created above");
        self.gpu.ctx.queue.write_buffer(&slot.buffer, 0, bytes);
        Ok(())
    }
}
