use std::sync::mpsc;

use crate::core::Surface;
use yu_log::{Boundary, Diag};

use crate::wgpu::device::{code, GpuContext};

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

    fn row_layout(width: u32, height: u32) -> Result<(u64, u64), Diag> {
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
                        Diag::fatal(code::READBACK, Boundary::Platform)
                            .with_detail("readback row stride exceeds u32")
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
        let mut encoder = ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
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
            ctx.device
                .poll(wgpu::PollType::wait_indefinitely())
                .map_err(|err| {
                    Diag::fatal(code::READBACK, Boundary::Platform)
                        .with_detail(format!("waiting for region readback failed: {err}"))
                })?;
            receiver
                .recv()
                .map_err(|_| {
                    Diag::fatal(code::READBACK, Boundary::Platform)
                        .with_detail("region readback map callback lost")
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
                Diag::fatal(code::TARGET, yu_log::Boundary::Platform)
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
        Ok(Surface {
            width,
            height,
            rgba,
        })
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
            Diag::fatal(code::READBACK, Boundary::Platform)
                .with_detail("exact readback missing the buffer layout")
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
                return Err(Diag::fatal(code::READBACK, Boundary::Platform)
                    .with_detail("readback map callback lost"));
            }
        }
        self.receiver = None;
        if let Some(surface) = self.take_mapped()? {
            self.last = Some(surface);
        }
        Ok(())
    }

    fn take_mapped(&mut self) -> Result<Option<Surface>, Diag> {
        let (Some(buffer), Some((width, height, padded_row))) = (self.buffer.as_ref(), self.layout)
        else {
            return Ok(None);
        };
        let surface = {
            let slice = buffer.slice(..);
            let mapped = slice.get_mapped_range().map_err(|error| {
                Diag::fatal(code::TARGET, yu_log::Boundary::Platform)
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
            Surface {
                width,
                height,
                rgba,
            }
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
                .map_err(|_| {
                    Diag::fatal(code::READBACK, Boundary::Platform)
                        .with_detail("readback map callback lost")
                })?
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

pub fn read_texture(
    ctx: &GpuContext,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
) -> Result<Surface, Diag> {
    let mut cache = ReadbackCache::new();
    let encoder = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("yu-backend-wgpu read texture"),
        });
    cache.read_now(ctx, texture, width, height, encoder)
}

pub fn trim_bounds(
    ctx: &GpuContext,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
    mask: i64,
) -> Result<Option<(u32, u32, u32, u32)>, Diag> {
    trim_bounds_with(width, height, mask, |x, y, w, h| {
        read_region_now_cached(ctx, texture, (x, y), w, h)
    })
}

const TRIM_BAND: u32 = 64;

const TRIM_BAND_MAX: u32 = 512;

fn trim_bounds_with<F>(
    width: u32,
    height: u32,
    mask: i64,
    mut read: F,
) -> Result<Option<(u32, u32, u32, u32)>, Diag>
where
    F: FnMut(u32, u32, u32, u32) -> Result<Surface, Diag>,
{
    if width == 0 || height == 0 {
        return Ok(None);
    }
    if mask & 0xf == 0 {
        return Ok(Some((0, 0, width - 1, height - 1)));
    }
    let row_empty = |surface: &Surface, row: u32| -> bool {
        let stride = surface.width as usize;
        (0..surface.width).all(|x| surface.rgba[(row as usize * stride + x as usize) * 4 + 3] == 0)
    };
    let col_empty = |surface: &Surface, col: u32| -> bool {
        let stride = surface.width as usize;
        (0..surface.height)
            .all(|y| surface.rgba[((y as usize) * stride + col as usize) * 4 + 3] == 0)
    };

    let mut top = 0u32;
    if mask & 8 != 0 {
        let mut y = 0u32;
        let mut band = TRIM_BAND;
        'top: loop {
            let band_h = (height - y).min(band);
            let surface = read(0, y, width, band_h)?;
            for row in 0..band_h {
                if !row_empty(&surface, row) {
                    top = y + row;
                    break 'top;
                }
            }
            y += band_h;
            band = band.saturating_mul(2).min(TRIM_BAND_MAX);
            if y >= height {
                return Ok(None);
            }
        }
    }

    let mut bottom = height - 1;
    if mask & 4 != 0 {
        let mut end = height;
        let mut band = TRIM_BAND;
        'bottom: loop {
            let start = end.saturating_sub(band);
            let band_h = end - start;
            let surface = read(0, start, width, band_h)?;
            for row in (0..band_h).rev() {
                if !row_empty(&surface, row) {
                    bottom = start + row;
                    break 'bottom;
                }
            }
            end = start;
            band = band.saturating_mul(2).min(TRIM_BAND_MAX);
            if end == 0 {
                return Ok(None);
            }
        }
    }
    if top > bottom {
        return Ok(None);
    }

    let rows = bottom - top + 1;
    let mut left = 0u32;
    if mask & 2 != 0 {
        let mut x = 0u32;
        let mut band = TRIM_BAND;
        'left: loop {
            let band_w = (width - x).min(band);
            let surface = read(x, top, band_w, rows)?;
            for col in 0..band_w {
                if !col_empty(&surface, col) {
                    left = x + col;
                    break 'left;
                }
            }
            x += band_w;
            band = band.saturating_mul(2).min(TRIM_BAND_MAX);
            if x >= width {
                return Ok(None);
            }
        }
    }

    let mut right = width - 1;
    if mask & 1 != 0 {
        let mut end = width;
        let mut band = TRIM_BAND;
        'right: loop {
            let start = end.saturating_sub(band);
            let band_w = end - start;
            let surface = read(start, top, band_w, rows)?;
            for col in (0..band_w).rev() {
                if !col_empty(&surface, col) {
                    right = start + col;
                    break 'right;
                }
            }
            end = start;
            band = band.saturating_mul(2).min(TRIM_BAND_MAX);
            if end == 0 {
                return Ok(None);
            }
        }
    }
    if left > right {
        return Ok(None);
    }
    Ok(Some((left, top, right, bottom)))
}

pub fn dump_texture(
    ctx: &GpuContext,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, Diag> {
    let mut cache = ReadbackCache::new();
    let encoder = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_layout_pads_to_256() {
        let (padded, size) = ReadbackCache::row_layout(100, 10).expect("layout");
        assert_eq!(padded, 512);
        assert_eq!(size, 5120);
    }

    fn opaque_rect(width: u32, height: u32, rect: (u32, u32, u32, u32)) -> Vec<u8> {
        let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
        let (x0, y0, x1, y1) = rect;
        for y in y0..=y1 {
            for x in x0..=x1 {
                rgba[((y as usize) * (width as usize) + x as usize) * 4 + 3] = 255;
            }
        }
        rgba
    }

    fn trim_of(width: u32, height: u32, rgba: &[u8], mask: i64) -> Option<(u32, u32, u32, u32)> {
        trim_bounds_with(width, height, mask, |x, y, w, h| {
            let mut out = Vec::with_capacity((w as usize) * (h as usize) * 4);
            for row in y..y + h {
                let start = ((row as usize) * (width as usize) + x as usize) * 4;
                out.extend_from_slice(&rgba[start..start + (w as usize) * 4]);
            }
            Ok(Surface {
                width: w,
                height: h,
                rgba: out,
            })
        })
        .expect("trim")
    }

    #[test]
    fn banded_trim_matches_alpha_bounds() {
        let rgba = opaque_rect(10, 9, (3, 2, 6, 5));
        assert_eq!(trim_of(10, 9, &rgba, 15), Some((3, 2, 6, 5)));

        assert_eq!(trim_of(10, 9, &rgba, 8), Some((0, 2, 9, 8)));

        assert_eq!(trim_of(10, 9, &rgba, 1), Some((0, 0, 6, 8)));

        let empty = vec![0u8; 10 * 9 * 4];
        assert_eq!(trim_of(10, 9, &empty, 15), None);

        let full = opaque_rect(10, 9, (0, 0, 9, 8));
        assert_eq!(trim_of(10, 9, &full, 15), Some((0, 0, 9, 8)));
    }

    #[test]
    fn banded_trim_crosses_multiple_bands() {
        let rgba = opaque_rect(200, 200, (70, 80, 129, 139));
        assert_eq!(trim_of(200, 200, &rgba, 15), Some((70, 80, 129, 139)));
    }
}
