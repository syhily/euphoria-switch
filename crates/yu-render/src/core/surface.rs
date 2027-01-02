use crate::core::texture::Texture;

#[derive(Clone, Copy, Debug)]
pub struct BlitRect {
    pub x0: i64,
    pub y0: i64,
    pub x1: i64,
    pub y1: i64,
}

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
            yu_gfx::FrozenSurface::Fill(fill) if fill.canvas == fill.covered => {
                Self::new(fill.canvas.width, fill.canvas.height, fill.rgba)
            }
            yu_gfx::FrozenSurface::Asset(asset) if asset.is_full() => Self::from_texture(asset.pixels()),
            _ => {
                let Texture { width, height, rgba } = surface.to_texture();
                Self { width, height, rgba }
            }
        }
    }

    pub fn read_frozen(surface: &yu_gfx::FrozenSurface) -> Result<Self, yu_diag::Diag> {
        if let yu_gfx::FrozenSurface::Fill(fill) = surface
            && fill.canvas == fill.covered
        {
            return Ok(Self::new(fill.canvas.width, fill.canvas.height, fill.rgba));
        }
        surface.read_pixels(yu_gfx::HoldKind::LiveSurface).map(|pixels| Self {
            width: pixels.get().width,
            height: pixels.get().height,
            rgba: pixels.get().rgba.clone(),
        })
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

pub fn alloc_filled_rgba(pixel_count: usize, rgba: [u8; 4]) -> Vec<u8> {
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
    blit_rgba(src.width, src.height, &src.rgba, dst, BlitRect { x0, y0, x1, y1 });
}

pub fn blit_rgba(src_width: u32, src_height: u32, src_rgba: &[u8], dst: &mut Surface, rect: BlitRect) {
    let BlitRect { x0, y0, x1, y1 } = rect;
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

impl yu_gfx::surface::RgbaView for Surface {
    #[inline]
    fn rgba_width(&self) -> u32 {
        self.width
    }

    #[inline]
    fn rgba_height(&self) -> u32 {
        self.height
    }

    #[inline]
    fn rgba_bytes(&self) -> &[u8] {
        &self.rgba
    }
}
