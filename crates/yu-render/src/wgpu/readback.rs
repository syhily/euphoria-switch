mod texture;
mod trim;

use std::sync::mpsc;

pub use texture::dump_texture;
pub use texture::read_region_now_cached;
pub use texture::read_texture;
pub use trim::trim_bounds;
pub use trim::trim_bounds_with;
use yu_diag::Boundary;
use yu_diag::Diag;

use crate::core::Surface;
use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;

pub struct ReadbackCache {
    buffer: Option<wgpu::Buffer>,
    size: u64,

    layout: Option<(u32, u32, u64)>,

    receiver: Option<mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>>,

    last: Option<Surface>,
}

impl ReadbackCache {
    pub fn new() -> Self {
        Self {
            buffer: None,
            size: 0,
            layout: None,
            receiver: None,
            last: None,
        }
    }

    pub fn row_layout(width: u32, height: u32) -> Result<(u64, u64), Diag> {
        let unpadded_row = u64::from(width) * 4;
        let alignment = u64::from(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let padded_row = unpadded_row.div_ceil(alignment) * alignment;
        let size = padded_row.checked_mul(u64::from(height)).ok_or_else(|| {
            Diag::fatal(code::READBACK, Boundary::Platform)
                .with_detail(format!("readback buffer {width}x{height} size overflow"))
        })?;
        Ok((padded_row, size))
    }

    fn ensure_buffer(&mut self, ctx: &GpuContext, size: u64) -> Result<&wgpu::Buffer, Diag> {
        if self.size != size || self.buffer.is_none() {
            let buffer = ctx.checked_oom(&format!("readback buffer {size}B"), || {
                ctx.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("yu-backend-wgpu readback"),
                    size,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                })
            })?;
            self.buffer = Some(buffer);
            self.size = size;
        }
        Ok(self.buffer.as_ref().expect("buffer created above"))
    }

    fn record_copy(
        encoder: &mut wgpu::CommandEncoder,
        texture: &wgpu::Texture,
        buffer: &wgpu::Buffer,
        width: u32,
        height: u32,
        padded_row: u64,
    ) -> Result<(), Diag> {
        Self::record_copy_region(encoder, texture, buffer, 0, 0, width, height, padded_row)
    }

    #[allow(clippy::too_many_arguments)]
    fn record_copy_region(
        encoder: &mut wgpu::CommandEncoder,
        texture: &wgpu::Texture,
        buffer: &wgpu::Buffer,
        origin_x: u32,
        origin_y: u32,
        width: u32,
        height: u32,
        padded_row: u64,
    ) -> Result<(), Diag> {
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: origin_x,
                    y: origin_y,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(u32::try_from(padded_row).map_err(|_| {
                        Diag::fatal(code::READBACK, Boundary::Platform).with_detail("readback row stride exceeds u32")
                    })?),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        Ok(())
    }

    pub fn read_region_now(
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
            origin.0,
            origin.1,
            width,
            height,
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
                Diag::fatal(code::TARGET, yu_diag::Boundary::Platform)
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

    pub fn read(
        &mut self,
        ctx: &GpuContext,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
        mut encoder: wgpu::CommandEncoder,
    ) -> Result<Surface, Diag> {
        if width == 0 || height == 0 {
            return Err(Diag::fatal(code::READBACK, Boundary::Platform)
                .with_detail(format!("readback size is {width}x{height}")));
        }
        if self.receiver.is_some() {
            self.try_collect(ctx)?;
        }
        if self.receiver.is_some() {
            ctx.queue.submit(Some(encoder.finish()));
            return Ok(self.fallback(width, height));
        }
        let (padded_row, size) = Self::row_layout(width, height)?;
        {
            let buffer = self.ensure_buffer(ctx, size)?;
            Self::record_copy(&mut encoder, texture, buffer, width, height, padded_row)?;
        }
        self.layout = Some((width, height, padded_row));
        ctx.queue.submit(Some(encoder.finish()));
        if let Some(buffer) = self.buffer.as_ref() {
            let slice = buffer.slice(..);
            let (sender, receiver) = mpsc::channel();

            slice.map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
            self.receiver = Some(receiver);
        }
        Ok(self.fallback(width, height))
    }

    pub fn read_now(
        &mut self,
        ctx: &GpuContext,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
        mut encoder: wgpu::CommandEncoder,
    ) -> Result<Surface, Diag> {
        if width == 0 || height == 0 {
            return Err(Diag::fatal(code::READBACK, Boundary::Platform)
                .with_detail(format!("readback size is {width}x{height}")));
        }

        if self.receiver.is_some() {
            self.collect_blocking(ctx)?;
        }
        let (padded_row, size) = Self::row_layout(width, height)?;
        let buffer = self.ensure_buffer(ctx, size)?;
        Self::record_copy(&mut encoder, texture, buffer, width, height, padded_row)?;
        self.layout = Some((width, height, padded_row));
        ctx.queue.submit(Some(encoder.finish()));
        self.collect_blocking(ctx)?.ok_or_else(|| {
            Diag::fatal(code::READBACK, Boundary::Platform).with_detail("exact readback missing the buffer layout")
        })
    }

    fn fallback(&self, width: u32, height: u32) -> Surface {
        self.last
            .clone()
            .unwrap_or_else(|| Surface::new(width, height, [0, 0, 0, 255]))
    }

    fn try_collect(&mut self, ctx: &GpuContext) -> Result<(), Diag> {
        if ctx.device.poll(wgpu::PollType::Poll).is_err() {
            return Ok(());
        }
        let Some(receiver) = self.receiver.as_ref() else {
            return Ok(());
        };
        match receiver.try_recv() {
            Ok(Ok(())) => {}
            Ok(Err(err)) => {
                self.receiver = None;
                return Err(Diag::fatal(code::READBACK, Boundary::Platform)
                    .with_detail(format!("readback buffer map failed: {err}")));
            }
            Err(mpsc::TryRecvError::Empty) => return Ok(()),
            Err(mpsc::TryRecvError::Disconnected) => {
                self.receiver = None;
                return Err(Diag::fatal(code::READBACK, Boundary::Platform).with_detail("readback map callback lost"));
            }
        }
        self.receiver = None;
        if let Some(surface) = self.take_mapped()? {
            self.last = Some(surface);
        }
        Ok(())
    }

    fn take_mapped(&mut self) -> Result<Option<Surface>, Diag> {
        let (Some(buffer), Some((width, height, padded_row))) = (self.buffer.as_ref(), self.layout) else {
            return Ok(None);
        };
        let surface = {
            let slice = buffer.slice(..);
            let mapped = slice.get_mapped_range().map_err(|error| {
                Diag::fatal(code::TARGET, yu_diag::Boundary::Platform)
                    .with_detail(format!("readback buffer map failed: {error}"))
            })?;
            let unpadded_row = u64::from(width) * 4;
            let mut rgba = Vec::with_capacity((unpadded_row * u64::from(height)) as usize);
            for row in 0..height as usize {
                let start = row * padded_row as usize;
                let end = start + unpadded_row as usize;
                rgba.extend_from_slice(&mapped[start..end]);
            }
            drop(mapped);
            Surface { width, height, rgba }
        };
        buffer.unmap();
        Ok(Some(surface))
    }

    fn collect_blocking(&mut self, ctx: &GpuContext) -> Result<Option<Surface>, Diag> {
        if self.buffer.is_none() || self.layout.is_none() {
            return Ok(None);
        }

        if self.receiver.is_none() {
            if let Some(buffer) = self.buffer.as_ref() {
                let slice = buffer.slice(..);
                let (sender, receiver) = mpsc::channel();
                slice.map_async(wgpu::MapMode::Read, move |result| {
                    let _ = sender.send(result);
                });
                self.receiver = Some(receiver);
            }
        }
        self.poll_wait(ctx)?;
        if let Some(receiver) = self.receiver.as_ref() {
            receiver
                .recv()
                .map_err(|_| Diag::fatal(code::READBACK, Boundary::Platform).with_detail("readback map callback lost"))?
                .map_err(|err| {
                    Diag::fatal(code::READBACK, Boundary::Platform)
                        .with_detail(format!("readback buffer map failed: {err}"))
                })?;
            self.receiver = None;
        }
        self.take_mapped()
    }

    fn poll_wait(&self, ctx: &GpuContext) -> Result<(), Diag> {
        ctx.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map(|_| ())
            .map_err(|err| {
                Diag::fatal(code::READBACK, Boundary::Platform)
                    .with_detail(format!("waiting for GPU readback failed: {err}"))
            })
    }
}
