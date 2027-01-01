mod map;
mod region;

mod trim;

use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

pub use trim::trim_bounds;
pub use trim::trim_bounds_with;
use yu_diag::Boundary;
use yu_diag::Diag;

use crate::core::Surface;
use crate::wgpu::device::GpuContext;
use crate::wgpu::device::READBACK;

const READBACK_BUFFER_GRAIN: u64 = 256 * 1024;

pub(crate) const READBACK_WAIT_TIMEOUT: Duration = Duration::from_secs(5);

pub struct ReadbackCache {
    buffer: Option<wgpu::Buffer>,
    size: u64,
    layout: Option<(u32, u32, u64)>,
    receiver: Option<mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>>,
    submission: Option<wgpu::SubmissionIndex>,
    wait_timeout: Duration,
    last: Option<Arc<Surface>>,
}

impl ReadbackCache {
    pub fn new() -> Self {
        Self {
            buffer: None,
            size: 0,
            layout: None,
            receiver: None,
            submission: None,
            wait_timeout: READBACK_WAIT_TIMEOUT,
            last: None,
        }
    }

    pub fn set_wait_timeout(&mut self, timeout: Duration) {
        self.wait_timeout = timeout;
    }

    pub fn row_layout(width: u32, height: u32) -> Result<(u64, u64), Diag> {
        let unpadded_row = u64::from(width) * 4;
        let alignment = u64::from(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let padded_row = unpadded_row.div_ceil(alignment) * alignment;
        let size = padded_row.checked_mul(u64::from(height)).ok_or_else(|| {
            Diag::fatal(READBACK, Boundary::Platform)
                .with_detail(format!("readback buffer {width}x{height} size overflow"))
        })?;
        Ok((padded_row, size))
    }

    fn ensure_buffer(&mut self, ctx: &GpuContext, size: u64) -> Result<&wgpu::Buffer, Diag> {
        if self.size < size || self.buffer.is_none() {
            let capacity = size.div_ceil(READBACK_BUFFER_GRAIN) * READBACK_BUFFER_GRAIN;
            let buffer = ctx.checked_oom(&format!("readback buffer {capacity}B"), || {
                ctx.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("yu-backend-wgpu readback"),
                    size: capacity,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                })
            })?;
            self.buffer = Some(buffer);
            self.size = capacity;
        }
        Ok(self.buffer.as_ref().expect("buffer created above"))
    }

    pub(crate) fn capacity(&self) -> u64 {
        self.size
    }

    pub fn read(
        &mut self,
        ctx: &GpuContext,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
        encoder: wgpu::CommandEncoder,
    ) -> Result<Surface, Diag> {
        self.read_shared(ctx, texture, width, height, encoder, None)
            .map(Arc::unwrap_or_clone)
    }

    pub(crate) fn read_shared(
        &mut self,
        ctx: &GpuContext,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
        mut encoder: wgpu::CommandEncoder,
        prefix: Option<wgpu::CommandBuffer>,
    ) -> Result<Arc<Surface>, Diag> {
        if width == 0 || height == 0 {
            return Err(
                Diag::fatal(READBACK, Boundary::Platform).with_detail(format!("readback size is {width}x{height}"))
            );
        }
        if self.receiver.is_some() {
            self.try_collect(ctx)?;
        }
        if self.receiver.is_some() {
            self.submission = ctx
                .queue
                .submit(prefix.into_iter().chain(std::iter::once(encoder.finish())));
            return Ok(self.fallback(width, height));
        }
        let (padded_row, size) = Self::row_layout(width, height)?;
        {
            let buffer = self.ensure_buffer(ctx, size)?;
            Self::record_copy(&mut encoder, texture, buffer, width, height, padded_row)?;
        }
        self.layout = Some((width, height, padded_row));
        self.submission = ctx
            .queue
            .submit(prefix.into_iter().chain(std::iter::once(encoder.finish())));
        if let Some(buffer) = self.buffer.as_ref() {
            let slice = buffer.slice(..size);
            let (sender, receiver) = mpsc::channel();

            slice.map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
            self.receiver = Some(receiver);
        }
        Ok(self.fallback(width, height))
    }

    pub(crate) fn read_now(
        &mut self,
        ctx: &GpuContext,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
        encoder: wgpu::CommandEncoder,
    ) -> Result<Surface, Diag> {
        self.read_now_shared(ctx, texture, width, height, encoder, None)
            .map(Arc::unwrap_or_clone)
    }

    pub fn read_blocking(
        &mut self,
        ctx: &GpuContext,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
        encoder: wgpu::CommandEncoder,
    ) -> Result<Surface, Diag> {
        self.read_now(ctx, texture, width, height, encoder)
    }

    pub(crate) fn read_now_shared(
        &mut self,
        ctx: &GpuContext,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
        mut encoder: wgpu::CommandEncoder,
        prefix: Option<wgpu::CommandBuffer>,
    ) -> Result<Arc<Surface>, Diag> {
        if width == 0 || height == 0 {
            return Err(
                Diag::fatal(READBACK, Boundary::Platform).with_detail(format!("readback size is {width}x{height}"))
            );
        }

        if self.receiver.is_some() {
            self.collect_blocking(ctx)?;
        }
        let (padded_row, size) = Self::row_layout(width, height)?;
        let buffer = self.ensure_buffer(ctx, size)?;
        Self::record_copy(&mut encoder, texture, buffer, width, height, padded_row)?;
        self.layout = Some((width, height, padded_row));
        self.submission = ctx
            .queue
            .submit(prefix.into_iter().chain(std::iter::once(encoder.finish())));
        self.collect_blocking(ctx)?.ok_or_else(|| {
            Diag::fatal(READBACK, Boundary::Platform).with_detail("exact readback missing the buffer layout")
        })
    }

    pub(crate) fn read_now_region_shared(
        &mut self,
        ctx: &GpuContext,
        texture: &wgpu::Texture,
        origin: (u32, u32),
        width: u32,
        height: u32,
        mut encoder: wgpu::CommandEncoder,
    ) -> Result<Arc<Surface>, Diag> {
        if width == 0 || height == 0 {
            return Err(Diag::fatal(READBACK, Boundary::Platform)
                .with_detail(format!("region readback size is {width}x{height}")));
        }

        if self.receiver.is_some() {
            self.collect_blocking(ctx)?;
        }
        let (padded_row, size) = Self::row_layout(width, height)?;
        let buffer = self.ensure_buffer(ctx, size)?;
        Self::record_copy_region(
            &mut encoder,
            texture,
            buffer,
            map::CopyRegionRect {
                origin_x: origin.0,
                origin_y: origin.1,
                width,
                height,
            },
            padded_row,
        )?;
        self.layout = Some((width, height, padded_row));
        self.submission = ctx.queue.submit(Some(encoder.finish()));
        self.collect_blocking(ctx)?.ok_or_else(|| {
            Diag::fatal(READBACK, Boundary::Platform).with_detail("region readback missing the buffer layout")
        })
    }

    fn fallback(&self, width: u32, height: u32) -> Arc<Surface> {
        self.last
            .as_ref()
            .map_or_else(|| Arc::new(Surface::new(width, height, [0, 0, 0, 255])), Arc::clone)
    }
}

pub fn read_region_now_cached(
    ctx: &GpuContext,
    texture: &wgpu::Texture,
    origin: (u32, u32),
    width: u32,
    height: u32,
) -> Result<Surface, Diag> {
    let mut cache = ReadbackCache::new();
    cache.read_region_now(ctx, texture, origin, width, height)
}

pub fn read_texture(ctx: &GpuContext, texture: &wgpu::Texture, width: u32, height: u32) -> Result<Surface, Diag> {
    let mut cache = ReadbackCache::new();
    let encoder = ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("yu-backend-wgpu read texture"),
    });
    cache.read_now(ctx, texture, width, height, encoder)
}

pub fn dump_texture(ctx: &GpuContext, texture: &wgpu::Texture, width: u32, height: u32) -> Result<Vec<u8>, Diag> {
    let mut cache = ReadbackCache::new();
    let encoder = ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("yu-backend-wgpu dump texture"),
    });
    let surface = cache.read_now(ctx, texture, width, height, encoder)?;
    Ok(surface.rgba)
}

impl Default for ReadbackCache {
    fn default() -> Self {
        Self::new()
    }
}
