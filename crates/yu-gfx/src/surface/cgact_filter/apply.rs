use crate::surface::cgact_filter::CgactBlurKind;
use crate::surface::cgact_filter::CgactFilterOp;
use crate::surface::cgact_filter::CgactFilterOutput;
use crate::surface::cgact_filter::kernels::box_blur_rgba;
use crate::surface::cgact_filter::kernels::clamp_byte;
use crate::surface::cgact_filter::kernels::meido_channel;
use crate::surface::cgact_filter::kernels::mosaic_axis_blocks;
use crate::surface::cgact_filter::kernels::saido_bgr;
use crate::surface::cgact_filter::kernels::sepia_rgb;

struct FilterBounds {
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    ow: i64,
    oh: i64,
    is_sub: bool,
    covers_whole: bool,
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
    let b = FilterBounds {
        x0,
        y0,
        x1,
        y1,
        ow: (x1 - x0 + 1).max(0),
        oh: (y1 - y0 + 1).max(0),
        is_sub: !covers_whole,
        covers_whole,
    };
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

    let (out_w, out_h, out_rgba, flag7e) = match op {
        CgactFilterOp::Saido(_)
        | CgactFilterOp::Akarusa(_)
        | CgactFilterOp::Reverse
        | CgactFilterOp::Meido(_)
        | CgactFilterOp::Sepia
        | CgactFilterOp::Mono(_) => tone_filters(src, w, h, &b, &px, op),
        CgactFilterOp::Horizontal | CgactFilterOp::Vertical | CgactFilterOp::Raster { .. } | CgactFilterOp::Trim(_) => {
            geometry_filters(w, h, &b, &px, op)
        }
        CgactFilterOp::Mosaic(_)
        | CgactFilterOp::RectPaint(_)
        | CgactFilterOp::RectPaint2(_)
        | CgactFilterOp::RectPaint3(_)
        | CgactFilterOp::Blur { .. } => region_effects(src, w, h, &b, &px, op),
    };

    CgactFilterOutput {
        rgba: out_rgba,
        width: out_w,
        height: out_h,
        flag7e,
    }
}

fn tone_filters(
    src: &[u8],
    w: i64,
    h: i64,
    b: &FilterBounds,
    px: &impl Fn(i64, i64) -> [i64; 4],
    op: CgactFilterOp,
) -> (u32, u32, Vec<u8>, Option<bool>) {
    let FilterBounds {
        x0,
        y0,
        x1,
        y1,
        ow,
        oh,
        is_sub,
        ..
    } = *b;
    match op {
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
            (ow as u32, oh as u32, out, None)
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
            (ow as u32, oh as u32, out, None)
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
            (ow as u32, oh as u32, out, None)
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
            (ow as u32, oh as u32, out, None)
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
            (w as u32, h as u32, out, None)
        }
        _ => unreachable!(),
    }
}

fn geometry_filters(
    w: i64,
    h: i64,
    b: &FilterBounds,
    px: &impl Fn(i64, i64) -> [i64; 4],
    op: CgactFilterOp,
) -> (u32, u32, Vec<u8>, Option<bool>) {
    let FilterBounds {
        x0,
        y0,
        x1,
        y1,
        ow,
        oh,
        is_sub,
        ..
    } = *b;
    match op {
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
            (ow as u32, oh as u32, out, None)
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
            (ow as u32, oh as u32, out, None)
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
            (nw as u32, nh as u32, out, None)
        }
        _ => unreachable!(),
    }
}

fn region_effects(
    src: &[u8],
    w: i64,
    h: i64,
    b: &FilterBounds,
    px: &impl Fn(i64, i64) -> [i64; 4],
    op: CgactFilterOp,
) -> (u32, u32, Vec<u8>, Option<bool>) {
    let FilterBounds {
        x0,
        y0,
        x1,
        y1,
        ow,
        oh,
        is_sub,
        covers_whole,
    } = *b;
    match op {
        CgactFilterOp::Mosaic(setv) => {
            let bx = mosaic_axis_blocks(ow as usize, setv);
            let by = mosaic_axis_blocks(oh as usize, setv);
            let mut out = vec![0u8; (ow * oh * 4) as usize];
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
                            let di = (yy * ow as usize + xx) * 4;
                            out[di] = avg[0];
                            out[di + 1] = avg[1];
                            out[di + 2] = avg[2];
                            out[di + 3] = a;
                        }
                    }
                }
            }
            (ow as u32, oh as u32, out, None)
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
            let flag7e = match op {
                CgactFilterOp::RectPaint2(_) => Some(!((setv & 0xff) as u8 == 255 && covers_whole)),
                CgactFilterOp::RectPaint3(_) => Some(!(a == 255 && covers_whole)),
                _ => None,
            };
            (w as u32, h as u32, out, flag7e)
        }
        CgactFilterOp::Blur { kind, set, alpha_aware } => {
            let r = set.max(1);
            let (bw, bh) = if is_sub { (ow, oh) } else { (w, h) };
            let sub_src = if is_sub {
                let mut sub = Vec::with_capacity((bw * bh * 4) as usize);
                for yy in 0..bh {
                    for xx in 0..bw {
                        for v in px(x0 + xx, y0 + yy) {
                            sub.push(v as u8);
                        }
                    }
                }
                sub
            } else {
                src[..(bw * bh * 4) as usize].to_vec()
            };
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
            (bw as u32, bh as u32, out, None)
        }
        _ => unreachable!(),
    }
}
