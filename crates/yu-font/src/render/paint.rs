use crate::TextStyle;
use crate::color::Rgb;
use crate::color::Rgba;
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
