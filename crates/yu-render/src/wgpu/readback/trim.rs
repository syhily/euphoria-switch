use yu_diag::Diag;

use crate::core::Surface;
use crate::wgpu::device::GpuContext;
use crate::wgpu::readback::read_region_now_cached;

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

pub fn trim_bounds_with<F>(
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
        (0..surface.height).all(|y| surface.rgba[((y as usize) * stride + col as usize) * 4 + 3] == 0)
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
