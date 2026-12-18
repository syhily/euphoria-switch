use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Affine {
    pub bx: f64,
    pub by: f64,

    pub cx: f64,
    pub cy: f64,

    pub rx: f64,
    pub ry: f64,
    pub rz: f64,

    pub ex: f64,
    pub ey: f64,
    pub ez: f64,

    pub sd: i32,

    pub md: i32,

    pub qu: i8,

    pub flags: i16,
}

impl Affine {
    pub const fn engine_default() -> Self {
        Self {
            bx: 10000.0,
            by: 10000.0,
            cx: 0.0,
            cy: 0.0,
            rx: 0.0,
            ry: 0.0,
            rz: 0.0,
            ex: 0.0,
            ey: 0.0,
            ez: 0.0,
            sd: 0x80,
            md: 0x0080_8080,
            qu: 0,
            flags: 0,
        }
    }

    pub fn is_default(&self) -> bool {
        *self == Self::engine_default()
    }

    pub fn has_unimplemented_effect_fields(&self) -> bool {
        self.rz != 0.0
            || self.ex != 0.0
            || self.ey != 0.0
            || self.sd != 0x80
            || self.md != 0x0080_8080
            || self.flags != 0
    }
}

impl Default for Affine {
    fn default() -> Self {
        Self::engine_default()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Transform {
    pub x: f64,

    pub y: f64,

    pub affine: Affine,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Transition {
    pub t: i16,

    pub ta: i16,

    pub tid: Option<LayerId>,

    pub tid_raw: Option<Vec<u8>>,

    pub tid_no: Option<i64>,
}

impl Default for Transition {
    fn default() -> Self {
        Self {
            t: 256,
            ta: 0,
            tid: None,
            tid_raw: None,
            tid_no: None,
        }
    }
}

impl Transition {
    pub fn fade_value(&self) -> Option<f64> {
        if self.ta < 0 {
            return None;
        }
        Some(f64::from(self.t.clamp(0, 256)))
    }

    pub fn is_complete(&self) -> bool {
        self.t >= 256
    }
}

pub fn mask_transition_alpha(mask_b: u8, t: i16, ta: i16, layer_a: i16) -> u8 {
    let t = i32::from(t.clamp(0, 256));
    let la = i32::from(layer_a.clamp(0, 256));
    if t <= 0 || la <= 0 {
        return 0;
    }
    let raw = if t >= 256 {
        256
    } else {
        let ta = i32::from(ta.clamp(0, 256));
        let m = i32::from(mask_b);
        if ta >= 256 {
            if m < 256 - t {
                0
            } else {
                256
            }
        } else {
            let v = ((m * ta) >> 1) + (ta >> 1) * t - 128 * ta + t;
            (v.min(255) + 1).max(0)
        }
    };
    let eff = (raw * la) >> 8;
    if eff <= 1 {
        0
    } else {
        ((f64::from(eff.min(256)) / 256.0) * 255.0).round() as u8
    }
}

pub fn mask_transition_normal(
    dst: [u8; 4],
    src: [u8; 4],
    mask: [u8; 4],
    t: i16,
    ta: i16,
    layer_a: i16,
    pixel_alpha: bool,
) -> Option<[u8; 4]> {
    let t = i32::from(t);
    let ta = i32::from(ta.clamp(0, 256));
    let la = i32::from(layer_a.clamp(0, 256));
    if t <= 0 || la <= 0 {
        return Some(dst);
    }
    if t >= 256 {
        return None;
    }
    let lut_weight = |m: i32| -> i32 {
        let raw = if ta >= 256 {
            if m < 256 - t {
                0
            } else {
                256
            }
        } else {
            let v = ((m * ta) >> 1) + (ta >> 1) * t - 128 * ta + t;
            let v = if v > 255 { 255 } else { v };
            v + 1
        };
        (raw * la) >> 8
    };
    let mut out = dst;
    let blue = i32::from(mask[2]);
    if pixel_alpha || la < 256 {
        let w = lut_weight(blue);
        if w <= 1 {
            return Some(dst);
        }
        if pixel_alpha {
            let prod = i32::from(src[3]) * w;
            for c in 0..3 {
                let d = i32::from(dst[c]);
                let s = i32::from(src[c]);
                out[c] = (d + (((s - d) * prod) >> 16)) as u8;
            }
        } else {
            for c in 0..3 {
                let d = i32::from(dst[c]);
                let s = i32::from(src[c]);
                out[c] = (d - (((d - s) * w) >> 8)) as u8;
            }
        }
        return Some(out);
    }
    if ta >= 256 {
        let w = lut_weight(blue);
        if w <= 1 {
            return Some(dst);
        }
        for c in 0..3 {
            let d = i32::from(dst[c]);
            let s = i32::from(src[c]);
            out[c] = (d - (((d - s) * w) >> 8)) as u8;
        }
        return Some(out);
    }
    let base = t + (ta >> 1) * t - 128 * ta;
    for c in 0..4 {
        let raw = i32::from(mask[c]) * (ta >> 1) + base;
        let w = raw.clamp(0, 255) + 1;
        let d = i32::from(dst[c]);
        let s = i32::from(src[c]);
        out[c] = (d + ((s * w) >> 8) - ((d * w) >> 8)) as u8;
    }
    Some(out)
}
