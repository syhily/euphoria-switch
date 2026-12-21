#[inline]
pub(super) fn clamp_byte(v: i64) -> u8 {
    v.clamp(0, 255) as u8
}

#[inline]
pub(super) fn tdiv(a: i64, b: i64) -> i64 {
    if b == 0 { 0 } else { a / b }
}

#[inline]
pub(super) fn meido_channel(x: i64, v: i64) -> i64 {
    let hi = (v - 0x80).max(0);
    let lo = (0x80 - v).max(0);
    let delta = (((255 - x) * hi) >> 7) - ((x * lo) >> 7);
    (x + delta) & 0xff
}

pub(super) fn saido_bgr(b: i64, g: i64, r: i64, setv: i64) -> [u8; 3] {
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

pub(super) fn sepia_rgb(r: i64, g: i64, b: i64) -> [u8; 3] {
    let base = (117 * b + 601 * g + 306 * r) << 10;
    [
        clamp_byte(tdiv(base + 0x11e1400, 1 << 20)),
        clamp_byte(tdiv(base - 0x46361, 1 << 20)),
        clamp_byte(tdiv(base - 0x2c33311, 1 << 20)),
    ]
}

pub(super) fn mosaic_axis_blocks(n: usize, s_param: i64) -> Vec<(usize, usize)> {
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

pub(super) fn box_blur_rgba(src: &[u8], w: usize, h: usize, r: i64, horizontal: bool, avg_alpha: bool) -> Vec<u8> {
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
