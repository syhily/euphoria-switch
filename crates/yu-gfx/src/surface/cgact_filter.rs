use crate::SizeU32;
use crate::surface::FrozenSurface;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CgactBlurKind {
    Box,
    HorizontalSliding,
    VerticalSliding,
    MultiScale,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CgactFilterOp {
    Saido(i64),
    Meido(i64),
    Sepia,
    Akarusa(i64),
    Mono(i64),
    Mosaic(i64),
    Horizontal,
    Vertical,
    Reverse,
    Raster {
        sin_amp: i64,
        cos_amp: i64,
        phase: i64,
    },
    RectPaint(i64),
    RectPaint2(i64),
    RectPaint3(i64),
    Trim(i64),
    Blur {
        kind: CgactBlurKind,
        set: i64,
        alpha_aware: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CgactFilterOutput {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub flag7e: Option<bool>,
}

#[inline]
fn clamp_byte(v: i64) -> u8 {
    v.clamp(0, 255) as u8
}

#[inline]
fn tdiv(a: i64, b: i64) -> i64 {
    if b == 0 { 0 } else { a / b }
}

#[inline]
fn meido_channel(x: i64, v: i64) -> i64 {
    let hi = (v - 0x80).max(0);
    let lo = (0x80 - v).max(0);
    let delta = (((255 - x) * hi) >> 7) - ((x * lo) >> 7);
    (x + delta) & 0xff
}

fn saido_bgr(b: i64, g: i64, r: i64, setv: i64) -> [u8; 3] {
    let l = (b + g + r) / 3;
    let cs = [b, g, r];
    if setv < 128 {
        let k = 128 - setv;
        return [
            clamp_byte(cs[0] + (((l - cs[0]) * k) >> 7)),
            clamp_byte(cs[1] + (((l - cs[1]) * k) >> 7)),
            clamp_byte(cs[2] + (((l - cs[2]) * k) >> 7)),
        ];
    }
    let k0 = setv - 128;
    let ds = [cs[0] - l, cs[1] - l, cs[2] - l];
    let trials = [
        cs[0] + ((ds[0] * k0) >> 7),
        cs[1] + ((ds[1] * k0) >> 7),
        cs[2] + ((ds[2] * k0) >> 7),
    ];
    let mut k = k0;
    for i in 0..3 {
        if trials[i] > 255 && ds[i] != 0 {
            k = k.min(tdiv((255 - cs[i]) * 128, ds[i]));
        }
        if trials[i] < 0 && ds[i] != 0 {
            k = k.min(tdiv(cs[i] * -128, ds[i]));
        }
    }
    [
        clamp_byte(cs[0] + ((ds[0] * k) >> 7)),
        clamp_byte(cs[1] + ((ds[1] * k) >> 7)),
        clamp_byte(cs[2] + ((ds[2] * k) >> 7)),
    ]
}

fn sepia_rgb(r: i64, g: i64, b: i64) -> [u8; 3] {
    let base = (117 * b + 601 * g + 306 * r) << 10;
    [
        clamp_byte(tdiv(base + 0x11e1400, 1 << 20)),
        clamp_byte(tdiv(base - 0x46361, 1 << 20)),
        clamp_byte(tdiv(base - 0x2c33311, 1 << 20)),
    ]
}

fn mosaic_axis_blocks(n: usize, s_param: i64) -> Vec<(usize, usize)> {
    if n == 0 {
        return Vec::new();
    }
    let s = s_param.max(1) as usize;
    let mid = n >> 1;
    let mut ys = mid;
    while ys >= s {
        ys -= s;
    }
    let mut blocks = Vec::new();
    if ys > 0 {
        blocks.push((0, ys.min(n)));
    }
    let mut cur = ys;
    while cur < n {
        blocks.push((cur, (cur + s).min(n)));
        cur += s;
    }
    blocks
}

fn box_blur_rgba(src: &[u8], w: usize, h: usize, r: i64, horizontal: bool, avg_alpha: bool) -> Vec<u8> {
    let r = r.max(1) as usize;
    let mut out = vec![0u8; src.len()];
    for y in 0..h {
        for x in 0..w {
            let (lo, hi) = if horizontal {
                (x.saturating_sub(r), (x + r).min(w.saturating_sub(1)))
            } else {
                (y.saturating_sub(r), (y + r).min(h.saturating_sub(1)))
            };
            let mut acc = [0u32; 4];
            for k in lo..=hi {
                let idx = if horizontal { y * w + k } else { k * w + x };
                for c in 0..4 {
                    acc[c] += u32::from(src[idx * 4 + c]);
                }
            }
            let cnt = (hi - lo + 1) as u32;
            let di = (y * w + x) * 4;
            for c in 0..3 {
                out[di + c] = (acc[c] / cnt) as u8;
            }
            out[di + 3] = if avg_alpha { (acc[3] / cnt) as u8 } else { src[di + 3] };
        }
    }
    out
}

pub fn apply_cgact_filter_rgba(
    src: &[u8],
    w: i64,
    h: i64,
    region: Option<(i64, i64, i64, i64)>,
    op: CgactFilterOp,
) -> CgactFilterOutput {
    let w = w.max(0);
    let h = h.max(0);
    if w == 0 || h == 0 {
        return CgactFilterOutput {
            rgba: Vec::new(),
            width: 0,
            height: 0,
            flag7e: None,
        };
    }
    let (rx0, ry0, rx2, ry2) = region.unwrap_or((0, 0, w - 1, h - 1));
    let covers_whole = rx0 <= 0 && ry0 <= 0 && rx2 >= w - 1 && ry2 >= h - 1 && rx2 >= rx0 && ry2 >= ry0;
    let x0 = rx0.clamp(0, w - 1);
    let y0 = ry0.clamp(0, h - 1);
    let x1 = rx2.clamp(0, w - 1);
    let y1 = ry2.clamp(0, h - 1);
    let is_sub = !covers_whole;
    let ow = (x1 - x0 + 1).max(0);
    let oh = (y1 - y0 + 1).max(0);
    let px = |sx: i64, sy: i64| -> [i64; 4] {
        if sx < 0 || sy < 0 || sx >= w || sy >= h {
            return [0; 4];
        }
        let i = ((sy * w + sx) as usize) * 4;
        [
            i64::from(src[i]),
            i64::from(src[i + 1]),
            i64::from(src[i + 2]),
            i64::from(src[i + 3]),
        ]
    };
    let mut flag7e = None;

    let (out_w, out_h, out_rgba) = match op {
        CgactFilterOp::Saido(setv) | CgactFilterOp::Akarusa(setv) => {
            let mut out = Vec::with_capacity((ow * oh * 4) as usize);
            for oy in 0..oh {
                for ox in 0..ow {
                    let (sx, sy) = if is_sub { (x0 + ox, y0 + oy) } else { (ox, oy) };
                    let p = px(sx, sy);
                    let rgb = if matches!(op, CgactFilterOp::Saido(_)) {
                        let bgr = saido_bgr(p[2], p[1], p[0], setv);
                        [bgr[2], bgr[1], bgr[0]]
                    } else {
                        [
                            clamp_byte(p[0] + setv - 128),
                            clamp_byte(p[1] + setv - 128),
                            clamp_byte(p[2] + setv - 128),
                        ]
                    };
                    let a = if is_sub { px(ox, y0 + oy)[3] } else { p[3] };
                    out.extend_from_slice(&[rgb[0], rgb[1], rgb[2], a as u8]);
                }
            }
            (ow as u32, oh as u32, out)
        }
        CgactFilterOp::Reverse => {
            let mut out = Vec::with_capacity((ow * oh * 4) as usize);
            for oy in 0..oh {
                for ox in 0..ow {
                    let (sx, sy) = if is_sub { (x0 + ox, y0 + oy) } else { (ox, oy) };
                    let p = px(sx, sy);
                    let alpha = if is_sub { px(ox, y0 + oy)[3] } else { p[3] };
                    out.extend_from_slice(&[(255 - p[0]) as u8, (255 - p[1]) as u8, (255 - p[2]) as u8, alpha as u8]);
                }
            }
            (ow as u32, oh as u32, out)
        }
        CgactFilterOp::Meido(setv) => {
            let tb = (setv & 255) as u8;
            let tg = ((setv >> 8) & 255) as u8;
            let tr = ((setv >> 16) & 255) as u8;
            let mut out = Vec::with_capacity((ow * oh * 4) as usize);
            for oy in 0..oh {
                for ox in 0..ow {
                    let (sx, sy) = if is_sub { (x0 + ox, y0 + oy) } else { (ox, oy) };
                    let p = px(sx, sy);
                    out.extend_from_slice(&[
                        meido_channel(p[0], i64::from(tr)) as u8,
                        meido_channel(p[1], i64::from(tg)) as u8,
                        meido_channel(p[2], i64::from(tb)) as u8,
                        p[3] as u8,
                    ]);
                }
            }
            (ow as u32, oh as u32, out)
        }
        CgactFilterOp::Sepia => {
            let mut out = Vec::with_capacity((ow * oh * 4) as usize);
            for oy in 0..oh {
                for ox in 0..ow {
                    let (sx, sy) = if is_sub { (x0 + ox, y0 + oy) } else { (ox, oy) };
                    let p = px(sx, sy);
                    let rgb = sepia_rgb(p[0], p[1], p[2]);
                    out.extend_from_slice(&[rgb[0], rgb[1], rgb[2], p[3] as u8]);
                }
            }
            (ow as u32, oh as u32, out)
        }
        CgactFilterOp::Horizontal | CgactFilterOp::Vertical => {
            let horiz = matches!(op, CgactFilterOp::Horizontal);
            let mut out = Vec::with_capacity((ow * oh * 4) as usize);
            for oy in 0..oh {
                for ox in 0..ow {
                    let (sx, sy) = if horiz {
                        if is_sub {
                            (w - 1 - x0 - ox, y0 + oy)
                        } else {
                            (w - 1 - ox, oy)
                        }
                    } else if is_sub {
                        (x0 + ox, y1 - y0 - oy)
                    } else {
                        (ox, h - 1 - oy)
                    };
                    let p = px(sx, sy);
                    out.extend_from_slice(&[p[0] as u8, p[1] as u8, p[2] as u8, p[3] as u8]);
                }
            }
            (ow as u32, oh as u32, out)
        }
        CgactFilterOp::Mono(threshold) => {
            let mut out = src.to_vec();
            if x1 >= x0 && y1 >= y0 {
                for yy in y0..=y1 {
                    for xx in x0..=x1 {
                        let p = px(xx, yy);
                        let v = if p[0] + p[1] + p[2] >= 3 * threshold {
                            255u8
                        } else {
                            0u8
                        };
                        let i = ((yy * w + xx) as usize) * 4;
                        out[i] = v;
                        out[i + 1] = v;
                        out[i + 2] = v;
                    }
                }
            }
            (w as u32, h as u32, out)
        }
        CgactFilterOp::Mosaic(setv) => {
            let bx = mosaic_axis_blocks(ow as usize, setv);
            let by = mosaic_axis_blocks(oh as usize, setv);
            let mut pixels = vec![[0u8; 4]; (ow * oh) as usize];
            for &(ya, ye) in &by {
                for &(xa, xe) in &bx {
                    let mut sum = [0i64; 3];
                    let cnt = ((xe - xa) * (ye - ya)) as i64;
                    if cnt == 0 {
                        continue;
                    }
                    for yy in ya..ye {
                        for xx in xa..xe {
                            let p = px(x0 + xx as i64, y0 + yy as i64);
                            for c in 0..3 {
                                sum[c] += p[c];
                            }
                        }
                    }
                    let avg = [(sum[0] / cnt) as u8, (sum[1] / cnt) as u8, (sum[2] / cnt) as u8];
                    for yy in ya..ye {
                        for xx in xa..xe {
                            let a = px(x0 + xx as i64, y0 + yy as i64)[3] as u8;
                            pixels[yy * ow as usize + xx] = [avg[0], avg[1], avg[2], a];
                        }
                    }
                }
            }
            let mut out = Vec::with_capacity(pixels.len() * 4);
            for p in pixels {
                out.extend_from_slice(&p);
            }
            (ow as u32, oh as u32, out)
        }
        CgactFilterOp::Raster {
            sin_amp,
            cos_amp,
            phase,
        } => {
            let cdeg: f32 = 0.017_453_292_384_743_69;
            let mut out = Vec::with_capacity((ow * oh * 4) as usize);
            for oy in 0..oh {
                for ox in 0..ow {
                    let a_y = ((y0 + oy + phase) as f32) * cdeg;
                    let a_x = ((x0 + ox + phase) as f32) * cdeg;
                    let shx = (a_y.sin() * sin_amp as f32) as i64;
                    let shy = (a_x.cos() * cos_amp as f32) as i64;
                    let rx = ox + shx;
                    let sx = if rx < 0 {
                        0
                    } else if rx > x1 {
                        x1 - 1
                    } else {
                        rx
                    };
                    let ry = (y0 + oy) + shy;
                    let sy = ry.clamp(y0, y1);
                    let p = px(sx, sy);
                    out.extend_from_slice(&[p[0] as u8, p[1] as u8, p[2] as u8, p[3] as u8]);
                }
            }
            (ow as u32, oh as u32, out)
        }
        CgactFilterOp::RectPaint(_) | CgactFilterOp::RectPaint2(_) | CgactFilterOp::RectPaint3(_) => {
            let setv = match op {
                CgactFilterOp::RectPaint(v) | CgactFilterOp::RectPaint2(v) | CgactFilterOp::RectPaint3(v) => v as u32,
                _ => 0,
            };
            let mut out = src.to_vec();
            let [b, g, r, a] = setv.to_le_bytes();
            if x1 >= x0 && y1 >= y0 {
                for yy in y0..=y1 {
                    for xx in x0..=x1 {
                        let i = ((yy * w + xx) as usize) * 4;
                        match op {
                            CgactFilterOp::RectPaint(_) => out[i..i + 4].copy_from_slice(&[r, g, b, 255]),
                            CgactFilterOp::RectPaint2(_) => out[i + 3] = b,
                            CgactFilterOp::RectPaint3(_) => out[i..i + 4].copy_from_slice(&[r, g, b, a]),
                            _ => unreachable!(),
                        }
                    }
                }
            }
            flag7e = match op {
                CgactFilterOp::RectPaint2(_) => Some(!((setv & 0xff) as u8 == 255 && covers_whole)),
                CgactFilterOp::RectPaint3(_) => Some(!(a == 255 && covers_whole)),
                _ => None,
            };
            (w as u32, h as u32, out)
        }
        CgactFilterOp::Trim(mask) => {
            let mut left = 0;
            if mask & 2 != 0 {
                while left < w && (0..h).all(|y| px(left, y)[3] == 0) {
                    left += 1;
                }
            }
            let mut right = w;
            if mask & 1 != 0 {
                while right > left && (0..h).all(|y| px(right - 1, y)[3] == 0) {
                    right -= 1;
                }
            }
            let mut top = 0;
            if mask & 8 != 0 {
                while top < h && (left..right).all(|x| px(x, top)[3] == 0) {
                    top += 1;
                }
            }
            let mut bot = h;
            if mask & 4 != 0 {
                while bot > top && (left..right).all(|x| px(x, bot - 1)[3] == 0) {
                    bot -= 1;
                }
            }
            let nw = (right - left).max(0);
            let nh = (bot - top).max(0);
            let mut out = Vec::with_capacity((nw * nh * 4) as usize);
            for yy in top..top + nh {
                for xx in left..left + nw {
                    let p = px(xx, yy);
                    out.extend_from_slice(&[p[0] as u8, p[1] as u8, p[2] as u8, p[3] as u8]);
                }
            }
            (nw as u32, nh as u32, out)
        }
        CgactFilterOp::Blur { kind, set, alpha_aware } => {
            let r = set.max(1);
            let (bw, bh) = if is_sub { (ow, oh) } else { (w, h) };
            let mut sub_src = Vec::with_capacity((bw * bh * 4) as usize);
            for yy in 0..bh {
                for xx in 0..bw {
                    let sx = if is_sub { x0 + xx } else { xx };
                    let sy = if is_sub { y0 + yy } else { yy };
                    for ch in 0..4 {
                        sub_src.push(px(sx, sy)[ch] as u8);
                    }
                }
            }
            let out = match kind {
                CgactBlurKind::Box => {
                    let mid = box_blur_rgba(&sub_src, bw as usize, bh as usize, r, true, alpha_aware);
                    box_blur_rgba(&mid, bw as usize, bh as usize, r, false, alpha_aware)
                }
                CgactBlurKind::HorizontalSliding | CgactBlurKind::MultiScale => {
                    box_blur_rgba(&sub_src, bw as usize, bh as usize, r, true, alpha_aware)
                }
                CgactBlurKind::VerticalSliding => {
                    box_blur_rgba(&sub_src, bw as usize, bh as usize, r, false, alpha_aware)
                }
            };
            (bw as u32, bh as u32, out)
        }
    };

    CgactFilterOutput {
        rgba: out_rgba,
        width: out_w,
        height: out_h,
        flag7e,
    }
}

pub fn resize_rgba(src: &[u8], w: i64, h: i64, dx: i64, dy: i64, dx2: i64, dy2: i64) -> Option<(Vec<u8>, u32, u32)> {
    let (nw, nh) = (w + dx + dx2, h + dy + dy2);
    if w <= 0 || h <= 0 || nw < 1 || nh < 1 || nw > 0x2000 || nh > 0x2000 {
        return None;
    }
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for chunk in out.chunks_exact_mut(4) {
        chunk.copy_from_slice(&[128, 128, 128, 0]);
    }
    let sx0 = (-dx).max(0);
    let sy0 = (-dy).max(0);
    let ddx0 = dx.max(0);
    let ddy0 = dy.max(0);
    let copy_w = (w - sx0).min(nw - ddx0);
    let copy_h = (h - sy0).min(nh - ddy0);
    if copy_w > 0 && copy_h > 0 {
        for row in 0..copy_h {
            let si = (((sy0 + row) * w + sx0) as usize) * 4;
            let di = (((ddy0 + row) * nw + ddx0) as usize) * 4;
            let count = (copy_w as usize) * 4;
            out[di..di + count].copy_from_slice(&src[si..si + count]);
        }
    }
    Some((out, nw as u32, nh as u32))
}

impl FrozenSurface {
    pub fn apply_cgact_filter(
        self,
        region: Option<(i64, i64, i64, i64)>,
        op: CgactFilterOp,
    ) -> (Self, SizeU32, Option<bool>) {
        let key = match &self {
            FrozenSurface::Asset(asset) => asset.key.clone(),
            FrozenSurface::Fill(_) => Default::default(),
        };
        let source_file = self.source_file().cloned();
        let tex = self.as_texture_cow();
        let out = apply_cgact_filter_rgba(&tex.rgba, i64::from(tex.width), i64::from(tex.height), region, op);
        let new_size = SizeU32 {
            width: out.width,
            height: out.height,
        };
        let flag = out.flag7e;
        let asset = crate::surface::FrozenAsset {
            key,
            source_file,
            storage: crate::surface::PixelStorage::Ready(std::rc::Rc::new(crate::surface::Texture {
                width: out.width,
                height: out.height,
                rgba: out.rgba,
            })),
            canvas: new_size,
            origin: (0, 0),
            covered: new_size,
            display: new_size,
        };
        let result = FrozenSurface::Asset(asset);
        (result, new_size, flag)
    }
}
