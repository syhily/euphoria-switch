use crate::core::texture::Texture;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Surface {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Surface {
    pub fn new(width: u32, height: u32, rgba: [u8; 4]) -> Self {
        let pixels = (width as usize).saturating_mul(height as usize);
        Self {
            width,
            height,
            rgba: alloc_filled_rgba(pixels, rgba),
        }
    }

    pub fn from_frozen(surface: &yu_gfx::FrozenSurface) -> Self {
        match surface {
            yu_gfx::FrozenSurface::Fill(fill) => Self::from_fill(*fill),
            yu_gfx::FrozenSurface::Asset(asset) => {
                let src = &asset.pixels;
                if asset.is_full() {
                    return Self::from_texture(src);
                }
                let ((x, y), size) = asset.region();
                let mut out = Self::new(src.width, src.height, [0; 4]);
                blit_rgba(
                    src.width,
                    src.height,
                    &src.rgba,
                    &mut out,
                    i64::from(x),
                    i64::from(y),
                    i64::from(x + size.width) - 1,
                    i64::from(y + size.height) - 1,
                );
                out
            }
        }
    }

    pub fn from_fill(fill: yu_gfx::FrozenFill) -> Self {
        let (width, height) = (fill.canvas.width, fill.canvas.height);
        if fill.canvas == fill.covered {
            return Self::new(width, height, fill.rgba);
        }
        let mut out = Self::new(width, height, [0; 4]);
        let row = fill.rgba.repeat(fill.covered.width as usize);
        for dst in out
            .rgba
            .chunks_exact_mut(width as usize * 4)
            .take(fill.covered.height as usize)
        {
            dst[..row.len()].copy_from_slice(&row);
        }
        out
    }

    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = ((y as usize) * (self.width as usize) + x as usize) * 4;
        Some([self.rgba[i], self.rgba[i + 1], self.rgba[i + 2], self.rgba[i + 3]])
    }

    pub fn set_pixel(&mut self, x: u32, y: u32, px: [u8; 4]) {
        let i = ((y as usize) * (self.width as usize) + x as usize) * 4;
        self.rgba[i..i + 4].copy_from_slice(&px);
    }

    pub fn from_texture(texture: &Texture) -> Self {
        Self {
            width: texture.width,
            height: texture.height,
            rgba: texture.rgba.clone(),
        }
    }
}

fn alloc_filled_rgba(pixel_count: usize, rgba: [u8; 4]) -> Vec<u8> {
    let byte_len = pixel_count.saturating_mul(4);
    if rgba == [0; 4] {
        return vec![0; byte_len];
    }
    if rgba.iter().all(|&channel| channel == rgba[0]) {
        return vec![rgba[0]; byte_len];
    }
    let tile_len = byte_len.min(16 * 1024);
    let mut out = Vec::with_capacity(byte_len);
    for _ in 0..tile_len / 4 {
        out.extend_from_slice(&rgba);
    }
    while out.len() < byte_len {
        let copy = (byte_len - out.len()).min(out.len());
        out.extend_from_within(..copy);
    }
    out
}

pub fn blit(src: &Surface, dst: &mut Surface, x0: i64, y0: i64, x1: i64, y1: i64) {
    blit_rgba(src.width, src.height, &src.rgba, dst, x0, y0, x1, y1);
}

pub fn blit_rgba(
    src_width: u32,
    src_height: u32,
    src_rgba: &[u8],
    dst: &mut Surface,
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
) {
    if x1 < x0 || y1 < y0 || src_width == 0 || src_height == 0 {
        return;
    }
    let x0 = x0.max(0);
    let y0 = y0.max(0);
    let x1 = x1.min(i64::from(src_width) - 1);
    let y1 = y1.min(i64::from(src_height) - 1);
    if x1 < x0 || y1 < y0 {
        return;
    }
    let run = ((x1 - x0 + 1) as u32).min(dst.width) as usize;
    if run == 0 {
        return;
    }
    let src_stride = src_width as usize * 4;
    let dst_stride = dst.width as usize * 4;
    for y in y0..=y1 {
        let dy = (y - y0) as u32;
        if dy >= dst.height {
            break;
        }
        let src_start = y as usize * src_stride + x0 as usize * 4;
        let dst_start = dy as usize * dst_stride;

        let available = src_rgba.len().saturating_sub(src_start);
        let bytes = (run * 4).min(available);
        if bytes == 0 {
            break;
        }
        let Some(dst_row) = dst.rgba.get_mut(dst_start..dst_start + bytes) else {
            break;
        };
        dst_row.copy_from_slice(&src_rgba[src_start..src_start + bytes]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filled_surface_matches_pixel_wise_construction() {
        for color in [[0, 0, 0, 0], [7, 7, 7, 7], [1, 2, 3, 4]] {
            for pixels in [0usize, 1, 17, 4096, 4097, 10_000] {
                let expected: Vec<u8> = (0..pixels).flat_map(|_| color).collect();
                assert_eq!(alloc_filled_rgba(pixels, color), expected);
            }
        }
    }
}
