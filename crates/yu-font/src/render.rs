mod font_renderer;
pub use font_renderer::FontRenderer;
mod compose_glyph;
use std::sync::Arc;

pub use compose_glyph::compose_glyph;
use yu_diag::Boundary;
use yu_diag::Diag;

use crate::cache::CacheLimits;
use crate::cache::CacheStats;
use crate::cache::GlyphCache;
use crate::cache::GlyphKey;
use crate::code;
use crate::color::Rgb;
use crate::color::Rgba;
use crate::image::GlyphBitmap;
use crate::image::GlyphImage;
use crate::image::GlyphRun;
use crate::raster::RasterParams;
use crate::raster::Rasterizer;
use crate::source::FaceId;
use crate::source::FaceOrigin;
use crate::source::FontSource;
use crate::style::DrawMode;
use crate::style::Gradation;
use crate::style::GradationScope;
use crate::style::Outline;
use crate::style::Shadow;
use crate::style::StylePolicy;
use crate::style::TextStyle;

const FALLBACK_MEMO_CAP: usize = 4096;

struct Blit<'a> {
    dst: &'a mut [u8],
    dw: u32,
    dh: u32,
    src: &'a [u8],
    sw: i32,
    sh: i32,
}

impl Blit<'_> {
    fn at(self, ox: i32, oy: i32) {
        for y in 0..self.sh {
            let dy = oy + y;
            if dy < 0 || dy >= self.dh as i32 {
                continue;
            }
            for x in 0..self.sw {
                let dx = ox + x;
                if dx < 0 || dx >= self.dw as i32 {
                    continue;
                }
                let s = self.src[(y * self.sw + x) as usize];
                let d = &mut self.dst[(dy as u32 * self.dw + dx as u32) as usize];
                *d = (*d).max(s);
            }
        }
    }
}

fn dilate(src: &[u8], w: i32, h: i32, radius: i32) -> (Vec<u8>, i32, i32) {
    let r = radius.max(0);
    let dw = w + r * 2;
    let dh = h + r * 2;
    let mut out = vec![0u8; (dw * dh) as usize];
    let full = (r as f32 - 0.5).max(0.0);
    let zero = r as f32 + 0.5;
    let search = r + 1;
    for y in 0..dh {
        for x in 0..dw {
            let sx = x - r;
            let sy = y - r;
            if sx >= 0 && sx < w && sy >= 0 && sy < h {
                let inside = src[(sy * w + sx) as usize];
                if inside > 0 {
                    out[(y * dw + x) as usize] = inside;
                    continue;
                }
            }
            let mut best = i32::MAX;
            'search: for dy in -search..=search {
                for dx in -search..=search {
                    let px = sx + dx;
                    let py = sy + dy;
                    if px < 0 || px >= w || py < 0 || py >= h {
                        continue;
                    }
                    if src[(py * w + px) as usize] >= 128 {
                        let d2 = dx * dx + dy * dy;
                        if d2 < best {
                            best = d2;
                        }
                        if best == 0 {
                            break 'search;
                        }
                    }
                }
            }
            if best == i32::MAX {
                continue;
            }
            let d = (best as f32).sqrt();
            let a = if d <= full {
                255.0
            } else if d >= zero {
                0.0
            } else {
                255.0 * (zero - d)
            };
            out[(y * dw + x) as usize] = a.round().clamp(0.0, 255.0) as u8;
        }
    }
    (out, -r, -r)
}

fn paint_solid(rgba: &mut [u8], w: u32, h: u32, cov: &[u8], color: Rgb) {
    for (i, &a) in cov.iter().enumerate().take((w as usize) * (h as usize)) {
        if a == 0 {
            continue;
        }
        let src = Rgba::new(color.r, color.g, color.b, a);
        let di = i * 4;
        let dst = Rgba::new(rgba[di], rgba[di + 1], rgba[di + 2], rgba[di + 3]);
        let o = src.over(dst);
        rgba[di..di + 4].copy_from_slice(&o.to_array());
    }
}

fn paint_gradient(
    rgba: &mut [u8],
    w: u32,
    h: u32,
    cov: &[u8],
    style: &TextStyle,
    origin_y: i32,
    range: Option<(f32, f32)>,
) {
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            let a = cov[i];
            if a == 0 {
                continue;
            }
            let (u, v) = match range {
                Some((top, bottom)) if bottom > top => {
                    let gy = origin_y as f32 + y as f32;
                    ((x as f32) / (w.max(2) - 1) as f32, (gy - top) / (bottom - top))
                }
                _ => (x as f32 / (w.max(2) - 1) as f32, y as f32 / (h.max(2) - 1) as f32),
            };
            let t = gradation_t(style.gradation, u, v);
            let color = style.color.lerp(style.color2, t);
            let src = Rgba::new(color.r, color.g, color.b, a);
            let di = i * 4;
            let dst = Rgba::new(rgba[di], rgba[di + 1], rgba[di + 2], rgba[di + 3]);
            let o = src.over(dst);
            rgba[di..di + 4].copy_from_slice(&o.to_array());
        }
    }
}

#[must_use]
pub fn gradation_t(gradation: Gradation, u: f32, v: f32) -> f32 {
    let octant = match gradation {
        Gradation::None => 0,
        Gradation::Direction { octant } => octant,
    };
    match octant {
        1 => v,
        2 => 1.0 - v,
        3 => u,
        4 => 1.0 - u,
        5 => (u + v) * 0.5,
        6 => (u + 1.0 - v) * 0.5,
        7 => (1.0 - u + v) * 0.5,
        8 => (2.0 - u - v) * 0.5,
        _ => 0.0,
    }
}

#[must_use]
pub fn rotate_image(img: &GlyphImage, degrees: f32) -> GlyphImage {
    if degrees == 0.0 || img.is_empty() {
        return img.clone();
    }
    let rad = degrees.to_radians();
    let (sin, cos) = rad.sin_cos();
    let corners = [
        (img.left as f32, img.top as f32),
        ((img.left + img.width as i32) as f32, img.top as f32),
        (img.left as f32, (img.top + img.height as i32) as f32),
        (
            (img.left + img.width as i32) as f32,
            (img.top + img.height as i32) as f32,
        ),
    ];
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for (x, y) in corners {
        let rx = x * cos - y * sin;
        let ry = x * sin + y * cos;
        min_x = min_x.min(rx);
        min_y = min_y.min(ry);
        max_x = max_x.max(rx);
        max_y = max_y.max(ry);
    }
    let left = min_x.floor() as i32;
    let top = min_y.floor() as i32;
    let width = (max_x.ceil() as i32 - left).max(1) as u32;
    let height = (max_y.ceil() as i32 - top).max(1) as u32;
    let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
    for dy in 0..height {
        for dx in 0..width {
            let rx = left as f32 + dx as f32 + 0.5;
            let ry = top as f32 + dy as f32 + 0.5;

            let x = rx * cos + ry * sin;
            let y = -rx * sin + ry * cos;
            if let Some((p, _)) = sample_bilinear(img, x, y) {
                let di = ((dy * width + dx) * 4) as usize;
                rgba[di..di + 4].copy_from_slice(&p.to_array());
            }
        }
    }
    GlyphImage {
        width,
        height,
        left,
        top,
        advance: img.advance,
        rgba,
    }
}

fn sample_bilinear(img: &GlyphImage, x: f32, y: f32) -> Option<(Rgba, f32)> {
    let fx = x - img.left as f32;
    let fy = y - img.top as f32;
    if fx < 0.0 || fy < 0.0 || fx >= img.width as f32 || fy >= img.height as f32 {
        return None;
    }
    let x0 = fx.floor() as i32;
    let y0 = fy.floor() as i32;
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let mut acc = [0f32; 4];
    let mut wsum = 0f32;
    for (ox, oy, w) in [
        (0, 0, (1.0 - tx) * (1.0 - ty)),
        (1, 0, tx * (1.0 - ty)),
        (0, 1, (1.0 - tx) * ty),
        (1, 1, tx * ty),
    ] {
        let px = x0 + ox;
        let py = y0 + oy;
        if px < 0 || py < 0 || px >= img.width as i32 || py >= img.height as i32 {
            continue;
        }
        let i = ((py as u32 * img.width + px as u32) * 4) as usize;
        let a = img.rgba[i + 3] as f32 / 255.0;

        acc[0] += img.rgba[i] as f32 * a * w;
        acc[1] += img.rgba[i + 1] as f32 * a * w;
        acc[2] += img.rgba[i + 2] as f32 * a * w;
        acc[3] += a * w;
        wsum += w;
    }
    if wsum <= 0.0 || acc[3] <= 0.0 {
        return Some((Rgba::TRANSPARENT, wsum));
    }
    let a = acc[3] / wsum;
    let un = |v: f32| (v / wsum / a).round().clamp(0.0, 255.0) as u8;
    Some((
        Rgba::new(un(acc[0]), un(acc[1]), un(acc[2]), (a * 255.0).round() as u8),
        wsum,
    ))
}

pub fn render_glyph_once(
    source: &FontSource,
    ch: char,
    style: &TextStyle,
    policy: StylePolicy,
) -> Result<GlyphImage, Diag> {
    style.validate(policy)?;
    let mut rasterizer = Rasterizer::new();
    let base = rasterizer.rasterize(
        source,
        style.face,
        ch,
        RasterParams {
            sx: style.sx,
            sy: style.sy,
            bold: style.bold,
            italic: style.italic,
            aa: style.aa,
        },
    )?;
    Ok(compose_glyph(base, style, None))
}

#[must_use]
pub fn dilate_coverage(src: &[u8], w: u32, h: u32, radius: u8) -> (Vec<u8>, u32, u32) {
    let (cov, _, _) = dilate(src, w as i32, h as i32, i32::from(radius));
    (cov, w + u32::from(radius) * 2, h + u32::from(radius) * 2)
}

#[must_use]
pub fn sample_outline(width: u8, color: Rgb) -> Outline {
    Outline::new(width, color)
}

#[must_use]
pub fn sample_shadow(dx: i16, dy: i16, color: Rgb) -> Shadow {
    Shadow::new(dx, dy, color)
}

pub fn check_face(source: &FontSource, face: FaceId) -> Result<(), Diag> {
    source.face_info(face).map(|_| ())
}
