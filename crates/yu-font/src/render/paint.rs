use crate::TextStyle;
use crate::color::Rgb;
use crate::color::Rgba;
use crate::image::GlyphImage;
use crate::render::gradation_t;

pub(super) struct Blit<'a> {
    pub(super) dst: &'a mut [u8],
    pub(super) dw: u32,
    pub(super) dh: u32,
    pub(super) src: &'a [u8],
    pub(super) sw: i32,
    pub(super) sh: i32,
}

impl Blit<'_> {
    pub(super) fn at(self, ox: i32, oy: i32) {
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

pub(super) fn dilate(src: &[u8], w: i32, h: i32, radius: i32) -> (Vec<u8>, i32, i32) {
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

pub(super) fn paint_solid(rgba: &mut [u8], w: u32, h: u32, cov: &[u8], color: Rgb) {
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

pub(super) fn paint_gradient(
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

pub(super) fn sample_bilinear(img: &GlyphImage, x: f32, y: f32) -> Option<(Rgba, f32)> {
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
