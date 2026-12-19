use crate::BlendMode;
use crate::surface::kernels::KernelBuild;
use crate::surface::kernels::KernelPath;
use crate::surface::kernels::cpu_kernel_mode;
use crate::surface::kernels::lerp;
use crate::surface::kernels::normal_opaque;
use crate::surface::kernels::normal_pixel_mmx;
use crate::surface::kernels::pixel_eff;
use crate::surface::kernels::sat;
use crate::surface::kernels::screen_full_mmx;
use crate::surface::kernels::table;

pub struct BlendParams<'a> {
    pub dst: [u8; 4],
    pub src: [u8; 4],
    pub mode: BlendMode,
    pub layer_a: i32,
    pub pixel_alpha: bool,
    pub path: KernelPath,
    pub carry: &'a mut [u32; 4],
    pub build: KernelBuild,
}

pub fn blend(input: BlendParams<'_>) -> [u8; 4] {
    let BlendParams {
        dst,
        src,
        mode,
        layer_a,
        pixel_alpha,
        path,
        carry,
        build,
    } = input;
    if layer_a <= 0 {
        return dst;
    }
    let mode = cpu_kernel_mode(mode);
    let d = dst.map(i32::from);
    let s = src.map(i32::from);
    let a = layer_a;
    let full = a >= 256;
    let sa = s[3];
    let mmx = path == KernelPath::Mmx;
    let mut out = dst;
    let per_pixel = |eff: i32, t: [i32; 4], out: &mut [u8; 4]| {
        for c in 0..3 {
            out[c] = sat(lerp(d[c], t[c], eff));
        }
    };
    match mode {
        BlendMode::Normal => {
            if !pixel_alpha {
                if full {
                    return src;
                }
                return normal_opaque(dst, src, a, mmx);
            }
            if mmx {
                return normal_pixel_mmx(dst, src, a, build, carry);
            }
            let eff = if full { sa + 1 } else { (((sa * a) >> 8) & 0xff) + 1 };
            for c in 0..3 {
                out[c] = sat(lerp(d[c], s[c], eff));
            }
        }
        BlendMode::Add => {
            let sum = std::array::from_fn::<i32, 4, _>(|c| (d[c] + s[c]).min(255));
            if !pixel_alpha {
                for c in 0..4 {
                    out[c] = if full {
                        sat(d[c] + s[c])
                    } else if mmx {
                        sat(d[c] + ((s[c] * a) >> 8))
                    } else {
                        sat(lerp(d[c], sum[c], a))
                    };
                }
            } else {
                per_pixel(pixel_eff(sa, a), sum, &mut out);
            }
        }
        BlendMode::Subtract => {
            let t = std::array::from_fn::<i32, 4, _>(|c| (s[c] - d[c]).max(0));
            if !pixel_alpha {
                for c in 0..4 {
                    out[c] = sat(lerp(d[c], t[c], if full { 256 } else { a }));
                }
            } else {
                per_pixel(pixel_eff(sa, a), t, &mut out);
            }
        }
        BlendMode::Multiply => {
            let t = std::array::from_fn::<i32, 4, _>(|c| table(mode, d[c], s[c]));
            if !pixel_alpha {
                if full {
                    for c in 0..4 {
                        out[c] = if mmx {
                            ((d[c] * (s[c] + 1)) >> 8) as u8
                        } else {
                            t[c] as u8
                        };
                    }
                } else {
                    for c in 0..4 {
                        out[c] = sat(lerp(d[c], t[c], a));
                    }
                }
            } else {
                per_pixel(pixel_eff(sa, a), t, &mut out);
            }
        }
        BlendMode::Screen => {
            let t = std::array::from_fn::<i32, 4, _>(|c| table(mode, d[c], s[c]));
            if !pixel_alpha {
                if full {
                    if mmx {
                        return screen_full_mmx(dst, src, carry, build);
                    }
                    for c in 0..4 {
                        out[c] = t[c] as u8;
                    }
                } else {
                    for c in 0..4 {
                        out[c] = sat(lerp(d[c], t[c], a));
                    }
                }
            } else {
                per_pixel(pixel_eff(sa, a), t, &mut out);
            }
        }
        BlendMode::Divide | BlendMode::Lighten | BlendMode::Darken | BlendMode::Difference | BlendMode::Exclusion => {
            let t = std::array::from_fn::<i32, 4, _>(|c| table(mode, d[c], s[c]));
            if !pixel_alpha {
                for c in 0..4 {
                    out[c] = if full {
                        t[c] as u8
                    } else if mode == BlendMode::Difference {
                        sat(d[c] + (t[c] - d[c]) * a / 256)
                    } else {
                        sat(lerp(d[c], t[c], a))
                    };
                }
            } else {
                per_pixel(pixel_eff(sa, a), t, &mut out);
            }
        }
        _ => unreachable!("cpu_kernel_mode maps every other mode to Normal"),
    }
    out
}

pub fn blend_pixel_isolated(dst: [u8; 4], src: [u8; 4], mode: BlendMode, layer_a: i16, pixel_alpha: bool) -> [u8; 4] {
    blend(BlendParams {
        dst,
        src,
        mode,
        layer_a: i32::from(layer_a),
        pixel_alpha,
        path: KernelPath::Mmx,
        carry: &mut [0; 4],
        build: KernelBuild::Game,
    })
}
