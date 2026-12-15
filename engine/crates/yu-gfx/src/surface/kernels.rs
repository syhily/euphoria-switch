//! Exact integer model of the YU-RIS 0.474 CPU scene compositor blend kernels
//! (RE-EUPHORIA.md §8.2.3). The reference is `reverse/scripts/blend_reference.py`; the evidence
//! is `reverse/evidence/cpu_blend_grid.tsv` (every mode × grey level × layer alpha × pixel alpha ×
//! flag7e on a 2x2 group) and `cpu_blend_rows.tsv` (7x5 group, 5x4 source at (1,1): odd width and
//! odd x offset exercise the scalar head/tail pixels and the row-to-row alignment flip).
//!
//! The compositor calls one kernel per row of a job: `kernel(dst_row, src_row, A, width * 4)` with
//! `A` the raw layer alpha (`img + 0x78`, 0..=256) and the kernel chosen from the layer kind
//! (`img + 0x7e` flag7e: opaque → table `0x787560`, per-pixel alpha → table `0x787600`), slot
//! `A >> 8`. `A == 0` never schedules a job. Inside the row:
//!
//! * Normal kernels (`0x4012a8`, `0x401d8c`, `0x4020d4`) first run scalar pixels until the dst
//!   pointer is 8-byte aligned; every other MMX kernel starts its pair loop at the row start.
//! * The pair loop covers 8 bytes per iteration; a 4-byte remainder (`width` odd) is scalar.
//!   Multiply at `A >= 256` (`0x4026a0`) handles one pixel per iteration, so it never has a
//!   scalar pixel.
//! * Scalar kernels compute `d + ((T - d) * eff >> 8)` (arithmetic shift); the MMX loops use
//!   `pavgb` / `pmulhuw` / `paddusb`, which round differently, so a pixel's result depends on its
//!   path. Opaque scalar kernels run over all four bytes of a pixel; per-pixel-alpha kernels touch
//!   B, G, R only.
//!
//! Buffers come from the CRT heap (8-byte aligned on win32), so a row's alignment is decided by
//! `(dst_y * dst_width + dst_x) & 1`; callers pass that byte offset to [`RowKernel::new`].

use crate::BlendMode;

/// Path a pixel takes inside its row call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KernelPath {
    Scalar,
    Mmx,
}

/// The mode the 0.474 CPU kernels implement: 0–9 have kernels, everything else (10–18, 98, 100)
/// falls back to Normal in the port (tables for 10–15 exist in the binary but are not reversed).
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

/// `d + ((t - d) * eff >> 8)` with the engine's `sarl` (floor).
#[inline]
fn lerp(d: i32, t: i32, eff: i32) -> i32 {
    d + ((t - d) * eff >> 8)
}

/// `pmulhuw`: high 16 bits of an unsigned 16 × 16 product.
#[inline]
fn hi(a: u32, b: u32) -> u32 {
    (a * b) >> 16
}

/// The 64K lookup tables built at start-up, indexed `dst + (src << 8)`.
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

/// Effective per-pixel factor of the per-pixel-alpha kernels (`0x414a7c`, `0x415424`, ...).
#[inline]
fn pixel_eff(sa: i32, a: i32) -> i32 {
    if a >= 256 {
        sa + 1
    } else {
        (sa + 1) * a >> 8
    }
}

/// Normal on an opaque layer with `A < 256` (`0x4012a8`): scalar `lerp(d, s, A)`; MMX uses the
/// same form for `A < 128`, `pavgb` (`(d + s + 1) >> 1`) for `A == 128` and the complement factor
/// `(256 - A) << 8` (`lerp(s, d, 256 - A)`) above.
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

/// Normal on a per-pixel-alpha layer, MMX loop: `0x4020d4` (`A >= 256`) multiplies the unshifted
/// source words by `(sa << 8) | src_R` and the destination words by that factor with the alpha
/// byte inverted; `0x401d8c` (`A < 256`) first folds the layer alpha into `e = (A * sa) >> 8` and
/// shifts the words by 8 instead. All four channels take part, and the source red leaks into each.
#[inline]
fn normal_pixel_mmx(dst: [u8; 4], src: [u8; 4], a: i32) -> [u8; 4] {
    let sa = u32::from(src[3]);
    std::array::from_fn(|c| {
        let (d, s) = (u32::from(dst[c]), u32::from(src[c]));
        let v = if a >= 256 {
            let factor = (sa << 8) | u32::from(src[2]);
            hi(s, factor) + hi(d, factor ^ 0xff00)
        } else {
            let e = (a as u32 * sa) >> 8;
            hi(s << 8, e) + hi(d << 8, e ^ 0xff)
        };
        sat(v as i32)
    })
}

/// Screen on an opaque layer with `A >= 256`, MMX loop (`0x402840`): `sat(d + max(0, s - P))` with
/// `P = hi16(word * s)`. `mm0`/`mm2` are never re-zeroed, so from the second pair on the B and R
/// words carry the low byte of the previous pair's products; `carry` is that product (zero for the
/// first pair) and receives the new one.
fn screen_full_mmx(dst: [u8; 4], src: [u8; 4], carry: &mut [u32; 4]) -> [u8; 4] {
    let words = [
        (u32::from(dst[0]) << 8) | (carry[0] & 0xff),
        u32::from(dst[1]) << 8,
        (u32::from(dst[2]) << 8) | (carry[1] & 0xff),
        u32::from(dst[3]) << 8,
    ];
    let product = std::array::from_fn(|c| hi(words[c], u32::from(src[c])));
    let out = std::array::from_fn(|c| {
        sat(i32::from(dst[c]) + (i32::from(src[c]) - product[c] as i32).max(0))
    });
    *carry = product;
    out
}

/// One pixel through the kernels. `layer_a` is the raw layer alpha, `pixel_alpha` the layer's
/// flag7e, `path` the pixel's path in its row call and `carry` the Screen pair state of its slot.
pub fn blend(
    dst: [u8; 4],
    src: [u8; 4],
    mode: BlendMode,
    layer_a: i32,
    pixel_alpha: bool,
    path: KernelPath,
    carry: &mut [u32; 4],
) -> [u8; 4] {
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
                return normal_pixel_mmx(dst, src, a);
            }
            let eff = if full {
                sa + 1
            } else {
                (((sa * a) >> 8) & 0xff) + 1
            };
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
                        sat(d[c] + (s[c] * a >> 8))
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
                        return screen_full_mmx(dst, src, carry);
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
        BlendMode::Divide
        | BlendMode::Lighten
        | BlendMode::Darken
        | BlendMode::Difference
        | BlendMode::Exclusion => {
            let t = std::array::from_fn::<i32, 4, _>(|c| table(mode, d[c], s[c]));
            if !pixel_alpha {
                for c in 0..4 {
                    out[c] = if full {
                        t[c] as u8
                    } else if mode == BlendMode::Difference {
                        // `0x415acc` scales the delta through a 16-bit table (0x5ce67e): truncation
                        // toward zero, unlike the `sarl` of every other scalar kernel.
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

/// State of one row call: walks the pixels in order through the kernel's three stages (scalar
/// head until the dst pointer is 8-byte aligned — Normal kernels only —, MMX pairs, scalar tail)
/// and carries the Screen pair products.
#[derive(Clone, Debug)]
pub struct RowKernel {
    mode: BlendMode,
    layer_a: i32,
    pixel_alpha: bool,
    head: bool,
    granularity: usize,
    offset: usize,
    remaining: usize,
    stage: Stage,
    pair_pixels_left: u8,
    carry: [[u32; 4]; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Head,
    Pairs,
    Tail,
}

impl RowKernel {
    /// `dst_offset`: byte offset of the row's first pixel from the (8-byte aligned) buffer base;
    /// `width`: pixels in the row call.
    pub fn new(
        mode: BlendMode,
        layer_a: i16,
        pixel_alpha: bool,
        dst_offset: usize,
        width: usize,
    ) -> Self {
        Self {
            mode,
            layer_a: i32::from(layer_a),
            pixel_alpha,
            head: cpu_kernel_mode(mode) == BlendMode::Normal,
            granularity: if cpu_kernel_mode(mode) == BlendMode::Multiply {
                4
            } else {
                8
            },
            offset: dst_offset,
            remaining: width * 4,
            stage: Stage::Head,
            pair_pixels_left: 0,
            carry: [[0; 4]; 2],
        }
    }

    /// Path of the next pixel.
    pub fn path(&self) -> KernelPath {
        match self.stage {
            Stage::Head => {
                if self.head && self.offset % 8 != 0 && self.remaining > 0 {
                    KernelPath::Scalar
                } else {
                    Stage::Pairs.path(self.remaining, self.pair_pixels_left, self.granularity)
                }
            }
            stage => stage.path(self.remaining, self.pair_pixels_left, self.granularity),
        }
    }

    /// Blends the next pixel of the row.
    pub fn blend(&mut self, dst: [u8; 4], src: [u8; 4]) -> [u8; 4] {
        let path = self.path();
        self.offset += 4;
        self.remaining = self.remaining.saturating_sub(4);
        let mut slot = 0;
        match (self.stage, path) {
            (Stage::Head, KernelPath::Scalar) => {}
            (Stage::Head, _) => self.stage = Stage::Pairs,
            _ => {}
        }
        match (self.stage, path) {
            (Stage::Pairs, KernelPath::Mmx) if self.granularity == 8 => {
                if self.pair_pixels_left == 0 {
                    self.pair_pixels_left = 1;
                } else {
                    self.pair_pixels_left = 0;
                    slot = 1;
                }
            }
            (Stage::Pairs, KernelPath::Scalar) => self.stage = Stage::Tail,
            _ => {}
        }
        blend(
            dst,
            src,
            self.mode,
            self.layer_a,
            self.pixel_alpha,
            path,
            &mut self.carry[slot],
        )
    }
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

/// One pixel with no row context (every caller that cannot know the row layout): the MMX path,
/// which is what an even-width image at an even x offset takes for every pixel.
pub fn blend_pixel_isolated(
    dst: [u8; 4],
    src: [u8; 4],
    mode: BlendMode,
    layer_a: i16,
    pixel_alpha: bool,
) -> [u8; 4] {
    blend(
        dst,
        src,
        mode,
        i32::from(layer_a),
        pixel_alpha,
        KernelPath::Mmx,
        &mut [0; 4],
    )
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn parse(text: &str) -> Vec<Vec<i32>> {
        text.lines()
            .skip(1)
            .filter(|line| !line.is_empty())
            .map(|line| {
                line.split('\t')
                    .map(|v| v.parse().expect("integer cell"))
                    .collect()
            })
            .collect()
    }

    fn mode(code: i32) -> BlendMode {
        BlendMode::from_code(i64::from(code)).unwrap()
    }

    /// Mirror of `blend_reference.py::check_grid`: every cell of the 2x2 probe (MMX path).
    #[test]
    fn blend_kernels_match_0474_compositor_grid() {
        let grid = include_str!("../../../../../reverse/evidence/cpu_blend_grid.tsv");
        let mut checked = 0;
        for row in parse(grid) {
            let [m, dst, src, a, sa, flag7e, r, g, b, al] =
                <[i32; 10]>::try_from(row.clone()).unwrap();
            let got = blend(
                [dst as u8, dst as u8, dst as u8, 255],
                [src as u8, src as u8, src as u8, sa as u8],
                mode(m),
                a,
                flag7e == 1,
                KernelPath::Mmx,
                &mut [0; 4],
            );
            assert_eq!(got, [r as u8, g as u8, b as u8, al as u8], "grid {row:?}");
            checked += 1;
        }
        assert_eq!(checked, 23040);
    }

    /// Mirror of `blend_reference.py::check_rows`: the 7x5 probe through [`RowKernel`], i.e. the
    /// scalar head/tail pixels and the Screen pair carry included.
    #[test]
    fn row_kernel_matches_0474_compositor_rows() {
        let text = include_str!("../../../../../reverse/evidence/cpu_blend_rows.tsv");
        let meta = include_str!("../../../../../reverse/evidence/cpu_blend_rows.json");
        let (group_w, src_w, src_x) = (7, 5, 1);
        assert!(meta.contains("\"group\":[7,5]") && meta.contains("\"src\":[5,4,1,1]"));
        let mut cells: BTreeMap<(i32, i32, i32), BTreeMap<i32, Vec<Vec<i32>>>> = BTreeMap::new();
        for row in parse(text) {
            let (head, _) = row.split_at(5);
            let [m, a, flag7e, _, y] = <[i32; 5]>::try_from(head.to_vec()).unwrap();
            cells
                .entry((m, a, flag7e))
                .or_default()
                .entry(y)
                .or_default()
                .push(row);
        }
        let mut checked = 0;
        for ((m, a, flag7e), by_y) in &cells {
            for (y, pixels) in by_y {
                let mut pixels = pixels.clone();
                pixels.sort_by_key(|row| row[3]);
                let mut kernel = RowKernel::new(
                    mode(*m),
                    *a as i16,
                    *flag7e == 1,
                    ((*y * group_w + src_x) * 4) as usize,
                    src_w as usize,
                );
                for row in &pixels {
                    let px: Vec<u8> = row[5..13].iter().map(|v| *v as u8).collect();
                    let want: Vec<u8> = row[13..17].iter().map(|v| *v as u8).collect();
                    assert_eq!(
                        kernel.blend(px[0..4].try_into().unwrap(), px[4..8].try_into().unwrap()),
                        <[u8; 4]>::try_from(want).unwrap(),
                        "rows {row:?}"
                    );
                    checked += 1;
                }
            }
        }
        assert_eq!(checked, 1200);
    }
}
