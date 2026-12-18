mod blend;
pub use blend::{blend, blend_pixel_isolated};
mod row_kernel;
pub use row_kernel::RowKernel;

use crate::BlendMode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KernelPath {
    Scalar,
    Mmx,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KernelBuild {
    Sdk,
    Game,
}

pub const fn cpu_kernel_mode(mode: BlendMode) -> BlendMode {
    match mode {
        BlendMode::Normal
        | BlendMode::Add
        | BlendMode::Subtract
        | BlendMode::Multiply
        | BlendMode::Divide
        | BlendMode::Screen
        | BlendMode::Lighten
        | BlendMode::Darken
        | BlendMode::Difference
        | BlendMode::Exclusion => mode,
        _ => BlendMode::Normal,
    }
}

#[inline]
fn sat(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

#[inline]
fn lerp(d: i32, t: i32, eff: i32) -> i32 {
    d + ((t - d) * eff >> 8)
}

#[inline]
fn hi(a: u32, b: u32) -> u32 {
    (a * b) >> 16
}

pub fn table(mode: BlendMode, d: i32, s: i32) -> i32 {
    let product = d * s / 255;
    match mode {
        BlendMode::Multiply => product,
        BlendMode::Divide => {
            if (d, s) == (0, 0) {
                0
            } else if d == 0 {
                255
            } else {
                (s * 255 / d).min(255)
            }
        }
        BlendMode::Screen => d + s - product,
        BlendMode::Lighten => d.max(s),
        BlendMode::Darken => d.min(s),
        BlendMode::Difference => (d - s).abs(),
        BlendMode::Exclusion => d + s - 2 * product,
        _ => unreachable!("no 64K table for {mode:?}"),
    }
}

#[inline]
fn pixel_eff(sa: i32, a: i32) -> i32 {
    if a >= 256 {
        sa + 1
    } else {
        (sa + 1) * a >> 8
    }
}

#[inline]
fn normal_opaque(dst: [u8; 4], src: [u8; 4], a: i32, mmx: bool) -> [u8; 4] {
    std::array::from_fn(|c| {
        let (d, s) = (i32::from(dst[c]), i32::from(src[c]));
        let v = if !mmx || a < 128 {
            lerp(d, s, a)
        } else if a == 128 {
            (d + s + 1) >> 1
        } else {
            lerp(s, d, 256 - a)
        };
        sat(v)
    })
}

#[inline]
fn normal_pixel_mmx(
    dst: [u8; 4],
    src: [u8; 4],
    a: i32,
    build: KernelBuild,
    carry: &mut [u32; 4],
) -> [u8; 4] {
    let sa = u32::from(src[3]);
    if a >= 256 {
        if build == KernelBuild::Game {
            let words = std::array::from_fn::<u32, 4, _>(|c| (u32::from(dst[c]) << 8) | carry[c]);
            let product = std::array::from_fn::<u32, 4, _>(|c| hi(words[c], 256 - sa));
            *carry = mm3_thread(product);
            return std::array::from_fn(|c| {
                sat((u32::from(src[c]) * (sa + 1) >> 8) as i32 + product[c] as i32)
            });
        }
        let factor = (sa << 8) | u32::from(src[0]);
        return std::array::from_fn(|c| {
            let (d, s) = (u32::from(dst[c]), u32::from(src[c]));
            sat((hi(s, factor) + hi(d, factor ^ 0xff00)) as i32)
        });
    }
    let e = (a as u32 * sa) >> 8;
    let (source, inverse) = match build {
        KernelBuild::Game => (e + 1, (e ^ 0xff) + 1),
        KernelBuild::Sdk => (e, e ^ 0xff),
    };
    std::array::from_fn(|c| {
        let (d, s) = (u32::from(dst[c]), u32::from(src[c]));
        sat((hi(s << 8, source) + hi(d << 8, inverse)) as i32)
    })
}

#[inline(always)]
fn mm3_thread(product: [u32; 4]) -> [u32; 4] {
    [
        product[1] & 0xff,
        product[2] >> 8,
        product[2] & 0xff,
        product[1] >> 8,
    ]
}

fn screen_full_mmx(
    dst: [u8; 4],
    src: [u8; 4],
    carry: &mut [u32; 4],
    build: KernelBuild,
) -> [u8; 4] {
    let words = [
        (u32::from(dst[0]) << 8) | (carry[1] & 0xff),
        u32::from(dst[1]) << 8,
        (u32::from(dst[2]) << 8) | (carry[2] & 0xff),
        u32::from(dst[3]) << 8,
    ];
    let bump = u32::from(build == KernelBuild::Game);
    let product = std::array::from_fn(|c| hi(words[c], u32::from(src[c]) + bump));
    let out = std::array::from_fn(|c| {
        sat(i32::from(dst[c]) + (i32::from(src[c]) - product[c] as i32).max(0))
    });
    *carry = product;
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Head,
    Pairs,
    Tail,
}

#[inline(always)]
fn normal_pixel_mmx_full(dst: [u8; 4], src: [u8; 4], mm3: &mut [u32; 4]) -> [u8; 4] {
    match src[3] {
        255 => {
            *mm3 = [0; 4];
            return src;
        }
        0 => {
            *mm3 = [u32::from(dst[1]), 0, u32::from(dst[2]), 0];
            return dst;
        }
        _ => {}
    }
    let sa = u32::from(src[3]);
    let words = std::array::from_fn::<u32, 4, _>(|c| (u32::from(dst[c]) << 8) | mm3[c]);
    let product = std::array::from_fn::<u32, 4, _>(|c| hi(words[c], 256 - sa));
    *mm3 = mm3_thread(product);
    std::array::from_fn(|c| sat((u32::from(src[c]) * (sa + 1) >> 8) as i32 + product[c] as i32))
}

#[inline(always)]
fn normal_pixel_mmx_part(dst: [u8; 4], src: [u8; 4], a: i32) -> [u8; 4] {
    let sa = u32::from(src[3]);
    let e = (a as u32 * sa) >> 8;
    std::array::from_fn(|c| {
        let (d, s) = (u32::from(dst[c]), u32::from(src[c]));
        sat((hi(s << 8, e + 1) + hi(d << 8, (e ^ 0xff) + 1)) as i32)
    })
}

#[inline(always)]
fn normal_pixel_scalar(dst: [u8; 4], src: [u8; 4], full: bool, a: i32) -> [u8; 4] {
    let sa = i32::from(src[3]);
    let eff = if full {
        sa + 1
    } else {
        (((sa * a) >> 8) & 0xff) + 1
    };
    let mut out = dst;
    for c in 0..3 {
        out[c] = sat(lerp(i32::from(dst[c]), i32::from(src[c]), eff));
    }
    out
}

impl Stage {
    fn path(self, remaining: usize, pair_pixels_left: u8, granularity: usize) -> KernelPath {
        match self {
            Stage::Head | Stage::Tail => KernelPath::Scalar,
            Stage::Pairs if pair_pixels_left > 0 || remaining >= granularity => KernelPath::Mmx,
            Stage::Pairs => KernelPath::Scalar,
        }
    }
}
