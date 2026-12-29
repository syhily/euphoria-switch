use yu_gfx::BlendMode;
use yu_test_support::soft::texture::Texture;

pub(crate) fn solid(w: u32, h: u32, px: [u8; 4]) -> Texture {
    Texture {
        width: w,
        height: h,
        rgba: px.iter().copied().cycle().take((w * h * 4) as usize).collect(),
    }
}

pub(crate) fn stage_reduce(src: [u8; 4], _layer: f64, a: f64, mode: BlendMode) -> (f64, f64, f64) {
    let tex = |i: usize| f64::from(src[i]) / 255.0;

    match mode.engine_effective() {
        BlendMode::Normal | BlendMode::Add => (tex(0), tex(1), tex(2)),
        BlendMode::Multiply | BlendMode::Darken => {
            (tex(0) * a + (1.0 - a), tex(1) * a + (1.0 - a), tex(2) * a + (1.0 - a))
        }
        _ => (tex(0) * a, tex(1) * a, tex(2) * a),
    }
}

pub(crate) fn merge_reference(lower: &Texture, upper: &Texture, merge2: bool) -> Texture {
    merge_reference_layers(lower, upper, merge2, 256, 256)
}

pub(crate) fn merge_reference_layers(
    lower: &Texture,
    upper: &Texture,
    merge2: bool,
    src_la: u32,
    dst_la: u32,
) -> Texture {
    let t1 = |d: i64, s: i64| d * s / 255;
    let t2 = |a: i64, s: i64| if a == 0 { 0 } else { 256 * s / a };
    let mut out = lower.clone();
    let w = out.width.min(upper.width);
    let h = out.height.min(upper.height);
    for y in 0..h {
        for x in 0..w {
            let ui = ((y * upper.width + x) * 4) as usize;
            let li = ((y * out.width + x) * 4) as usize;
            let la = i64::from(out.rgba[li + 3]);
            let ua = i64::from(upper.rgba[ui + 3]);
            let d = if merge2 { (la * i64::from(dst_la)) >> 8 } else { la };
            let alpha;
            if src_la == 256 {
                alpha = (d + ua - t1(d, ua)) & 255;
                let weight = t2(alpha, ua);
                for c in 0..3 {
                    let old = i64::from(out.rgba[li + c]);
                    let delta = i64::from(upper.rgba[ui + c]) - old;
                    out.rgba[li + c] = (old + ((delta * weight) >> 8)) as u8;
                }
            } else if merge2 {
                let t = ((ua + 1) * d) >> 8;
                let w2 = ((ua - t) * i64::from(src_la)) >> 8;
                alpha = (d + w2) & 255;
                for c in 0..3 {
                    let old = i64::from(out.rgba[li + c]);
                    let delta = ((i64::from(upper.rgba[ui + c]) - old) * i64::from(src_la)) >> 8;
                    out.rgba[li + c] = (old + delta * ua / (alpha + 1)) as u8;
                }
            } else {
                let w2 = ((ua - t1(la, ua)) * i64::from(src_la)) >> 8;
                alpha = (la + w2) & 255;
                let weight = t2(alpha, ua) * i64::from(src_la);
                for c in 0..3 {
                    let old = i64::from(out.rgba[li + c]);
                    let delta = i64::from(upper.rgba[ui + c]) - old;
                    out.rgba[li + c] = (old + ((delta * weight) >> 16)) as u8;
                }
            }
            out.rgba[li + 3] = alpha as u8;
        }
    }
    out
}

pub(crate) fn grid(w: u32, h: u32) -> Texture {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            rgba.extend_from_slice(&[(x as u8) * 10, (y as u8) * 10, 7, 200]);
        }
    }
    Texture {
        width: w,
        height: h,
        rgba,
    }
}

pub(crate) fn px_at(t: &Texture, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * t.width + x) * 4) as usize;
    [t.rgba[i], t.rgba[i + 1], t.rgba[i + 2], t.rgba[i + 3]]
}
