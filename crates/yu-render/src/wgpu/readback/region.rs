use std::sync::mpsc;

use yu_diag::Boundary;
use yu_diag::Diag;

use crate::core::Surface;
use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::readback::ReadbackCache;
use crate::wgpu::readback::map::CopyRegionRect;

impl ReadbackCache {
    pub(crate) fn read_region_now(
        &mut self,
        ctx: &GpuContext,
        texture: &wgpu::Texture,
        origin: (u32, u32),
        width: u32,
        height: u32,
    ) -> Result<Surface, Diag> {
        if width == 0 || height == 0 {
            return Err(Diag::fatal(code::READBACK, Boundary::Platform)
                .with_detail(format!("region readback size is {width}x{height}")));
        }
        let (padded_row, size) = Self::row_layout(width, height)?;

        let buffer = ctx.checked_oom(&format!("region readback {size}B"), || {
            ctx.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("yu-backend-wgpu region readback"),
                size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            })
        })?;
        let mut encoder = ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("yu-backend-wgpu region readback"),
        });
        Self::record_copy_region(
            &mut encoder,
            texture,
            &buffer,
            CopyRegionRect {
                origin_x: origin.0,
                origin_y: origin.1,
                width,
                height,
            },
            padded_row,
        )?;
        ctx.queue.submit(std::iter::once(encoder.finish()));
        {
            let slice = buffer.slice(..);
            let (sender, receiver) = mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
            ctx.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|err| {
                Diag::fatal(code::READBACK, Boundary::Platform)
                    .with_detail(format!("waiting for region readback failed: {err}"))
            })?;
            receiver
                .recv()
                .map_err(|_| {
                    Diag::fatal(code::READBACK, Boundary::Platform).with_detail("region readback map callback lost")
                })?
                .map_err(|err| {
                    Diag::fatal(code::READBACK, Boundary::Platform)
                        .with_detail(format!("region readback buffer map failed: {err}"))
                })?;
        }
        let mut rgba = Vec::with_capacity((u64::from(width) * 4 * u64::from(height)) as usize);
        {
            let slice = buffer.slice(..);
            let mapped = slice.get_mapped_range().map_err(|error| {
                Diag::fatal(code::READBACK, yu_diag::Boundary::Platform)
                    .with_detail(format!("readback buffer map failed: {error}"))
            })?;
            let unpadded_row = u64::from(width) * 4;
            for row in 0..height as usize {
                let start = row * padded_row as usize;
                let end = start + unpadded_row as usize;
                rgba.extend_from_slice(&mapped[start..end]);
            }
            drop(mapped);
        }
        buffer.unmap();
        Ok(Surface { width, height, rgba })
    }
}
