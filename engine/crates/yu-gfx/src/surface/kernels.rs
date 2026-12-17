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

pub fn blend(
    dst: [u8; 4],
    src: [u8; 4],
    mode: BlendMode,
    layer_a: i32,
    pixel_alpha: bool,
    path: KernelPath,
    carry: &mut [u32; 4],
    build: KernelBuild,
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
                return normal_pixel_mmx(dst, src, a, build, carry);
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
    slot: usize,
    carry: [[u32; 4]; 2],
    build: KernelBuild,
    mm3: [u32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Head,
    Pairs,
    Tail,
}

impl RowKernel {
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
            slot: 0,
            carry: [[0; 4]; 2],
            build: KernelBuild::Game,
            mm3: [0; 4],
        }
    }

    pub fn with_build(mut self, build: KernelBuild) -> Self {
        self.build = build;
        self
    }

    pub fn with_mm3(mut self, mm3: [u32; 4]) -> Self {
        self.mm3 = mm3;
        self
    }

    pub fn mm3(&self) -> [u32; 4] {
        self.mm3
    }

    fn uses_mm3(&self) -> bool {
        self.build == KernelBuild::Game
            && cpu_kernel_mode(self.mode) == BlendMode::Normal
            && self.pixel_alpha
            && self.layer_a >= 256
    }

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

    fn step(&mut self) -> KernelPath {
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
        self.slot = slot;
        path
    }

    pub fn blend(&mut self, dst: [u8; 4], src: [u8; 4]) -> [u8; 4] {
        let path = self.step();
        let slot = self.slot;
        let carry = if self.uses_mm3() && path == KernelPath::Mmx {
            &mut self.mm3
        } else {
            &mut self.carry[slot]
        };
        blend(
            dst,
            src,
            self.mode,
            self.layer_a,
            self.pixel_alpha,
            path,
            carry,
            self.build,
        )
    }

    pub fn blend_row(&mut self, dst: &mut [u8], src: &[u8]) {
        if self.layer_a <= 0 {
            return;
        }
        if cpu_kernel_mode(self.mode) != BlendMode::Normal || self.build != KernelBuild::Game {
            for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                let out = self.blend((*d).try_into().unwrap(), s.try_into().unwrap());
                d.copy_from_slice(&out);
            }
            return;
        }
        let a = self.layer_a;
        let full = a >= 256;
        if self.pixel_alpha && full {
            let pixels = dst.len() / 4;
            let head = usize::from(self.head && self.offset % 8 != 0) & usize::from(pixels > 0);
            let pairs = (pixels - head) & !1;
            let (dst, src) = (&mut *dst, &*src);
            if head == 1 {
                let out = normal_pixel_scalar(
                    dst[..4].try_into().unwrap(),
                    src[..4].try_into().unwrap(),
                    full,
                    a,
                );
                dst[..4].copy_from_slice(&out);
            }
            let body = &mut dst[head * 4..(head + pairs) * 4];
            let body_src = &src[head * 4..(head + pairs) * 4];
            for (d, s) in body.chunks_exact_mut(4).zip(body_src.chunks_exact(4)) {
                let out = normal_pixel_mmx_full(
                    d.try_into().unwrap(),
                    s.try_into().unwrap(),
                    &mut self.mm3,
                );
                d.copy_from_slice(&out);
            }
            if pairs != pixels - head {
                let at = (head + pairs) * 4;
                let out = normal_pixel_scalar(
                    dst[at..at + 4].try_into().unwrap(),
                    src[at..at + 4].try_into().unwrap(),
                    full,
                    a,
                );
                dst[at..at + 4].copy_from_slice(&out);
            }
            self.offset += 4 * pixels as usize;
            self.remaining = 0;
            self.stage = Stage::Tail;
            return;
        }
        for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
            let path = self.step();
            let dst: [u8; 4] = (*d).try_into().unwrap();
            let src: [u8; 4] = s.try_into().unwrap();
            let out = match (self.pixel_alpha, path) {
                (true, KernelPath::Mmx) => normal_pixel_mmx_part(dst, src, a),
                (true, KernelPath::Scalar) => normal_pixel_scalar(dst, src, full, a),
                (false, _) if full => src,
                (false, mmx) => normal_opaque(dst, src, a, mmx == KernelPath::Mmx),
            };
            d.copy_from_slice(&out);
        }
    }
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
        KernelBuild::Game,
    )
}

#[cfg(test)]
mod tests {
    fn rgba(px: [u8; 4]) -> [u8; 4] {
        [px[2], px[1], px[0], px[3]]
    }

    fn rgba_mm3(b: [u32; 4]) -> [u32; 4] {
        [b[2], b[1], b[0], b[3]]
    }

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

    /// `RowKernel::blend_row` is the per-pixel `blend` over whole rows: every mode, both
    /// flags, every alpha slot and the row shapes (aligned / misaligned, odd / even widths, with
    /// `mm3` threaded across rows) give identical bytes.
    #[test]
    fn blend_row_matches_per_pixel_blend() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut checked = 0;
        for m in [0, 1, 2, 3, 4, 5, 6, 7, 8, 9] {
            for flag7e in [false, true] {
                for a in [1i16, 85, 128, 200, 255, 256] {
                    for (offset, width) in
                        [(0usize, 5usize), (4, 5), (0, 4), (12, 3), (8, 1), (20, 7)]
                    {
                        let mut mm3 = [0u32; 4];
                        for _ in 0..3 {
                            let src: Vec<u8> =
                                (0..width * 4).map(|_| (next() & 0xff) as u8).collect();
                            let mut row_a: Vec<u8> =
                                (0..width * 4).map(|_| (next() & 0xff) as u8).collect();
                            let mut row_b = row_a.clone();
                            let mut per =
                                RowKernel::new(mode(m), a, flag7e, offset, width).with_mm3(mm3);
                            let mut whole =
                                RowKernel::new(mode(m), a, flag7e, offset, width).with_mm3(mm3);
                            for (d, s) in row_a.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                                let out =
                                    per.blend((*d).try_into().unwrap(), s.try_into().unwrap());
                                d.copy_from_slice(&out);
                            }
                            whole.blend_row(&mut row_b, &src);
                            assert_eq!(
                                row_a, row_b,
                                "mode {m} flag7e {flag7e} a {a} offset {offset} width {width}"
                            );
                            assert_eq!(per.mm3(), whole.mm3());
                            mm3 = whole.mm3();
                            checked += width;
                        }
                    }
                }
            }
        }
        assert!(checked > 5_000, "{checked} pixels compared");
    }

    /// Mirror of `blend_reference.py::check_grid`: every cell of the 2x2 probe (MMX path) on the
    /// 0.474 SDK runtime.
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
                KernelBuild::Sdk,
            );
            assert_eq!(got, [r as u8, g as u8, b as u8, al as u8], "grid {row:?}");
            checked += 1;
        }
        assert_eq!(checked, 23040);
    }

    /// `cpu_blend_grid_game.tsv` / `cpu_blend_rows_game.tsv` (`run_cpu_blend_grid.py --game`): the
    /// same two probes executed on the game build's compositor (`0x421ecd`) must agree with the
    /// port's game-build kernels exactly, `cpu_blend_mm3_game.json` must describe the `mm3` state
    /// the recorded pixel's kernel call started from, and `cpu_blend_grid_game_diff.json` must
    /// describe the SDK vs game comparison it claims.
    #[test]
    fn game_build_blend_grids_match_the_kernels_and_the_sdk_run() {
        use crate::test_evidence::{get, int, ints, rows};
        let mm3 = rows(include_str!(
            "../../../../../reverse/evidence/cpu_blend_mm3_game.flat.tsv"
        ));
        assert_eq!(get(&mm3, "kernel"), "\"0x4020f8\"");
        let bytes = |v: i64| {
            // -1: the cell's kernel never runs 0x4020f8, so the state is unused.
            let v = if v < 0 { 0 } else { v as u32 };
            [
                v & 0xff,
                (v >> 8) & 0xff,
                (v >> 16) & 0xff,
                (v >> 24) & 0xff,
            ]
        };
        let entries = ints(get(&mm3, "grid"));
        assert_eq!(entries.len(), 23040 * 7);
        let grid = include_str!("../../../../../reverse/evidence/cpu_blend_grid_game.tsv");
        let mut checked = 0;
        for (row, entry) in parse(grid).iter().zip(entries.chunks(7)) {
            // The game file carries the group's other three output pixels (12 columns) after the
            // ten cell columns (yu-render's renderer-level consumer); the kernel check reads the first.
            assert_eq!(row.len(), 22);
            let [m, dst, src, a, sa, flag7e, r, g, b, al] =
                <[i32; 10]>::try_from(row[..10].to_vec()).unwrap();
            assert_eq!(
                entry[..6],
                [
                    i64::from(m),
                    i64::from(dst),
                    i64::from(src),
                    i64::from(a),
                    i64::from(sa),
                    i64::from(flag7e)
                ],
                "mm3 entries follow the grid order"
            );
            let ran = m == 0 && flag7e == 1 && a >= 256;
            assert_eq!(
                entry[6] >= 0,
                ran,
                "only the per-pixel Normal A>=256 cells enter 0x4020f8"
            );
            let got = blend(
                [dst as u8, dst as u8, dst as u8, 255],
                [src as u8, src as u8, src as u8, sa as u8],
                mode(m),
                a,
                flag7e == 1,
                KernelPath::Mmx,
                &mut rgba_mm3(bytes(entry[6])),
                KernelBuild::Game,
            );
            assert_eq!(
                got,
                [r as u8, g as u8, b as u8, al as u8],
                "game grid {row:?}"
            );
            checked += 1;
        }
        assert_eq!(checked, 23040);
        check_rows(
            include_str!("../../../../../reverse/evidence/cpu_blend_rows_game.tsv"),
            KernelBuild::Game,
            Some(&mm3),
        );
        // Every capture cell that entered 0x4020f8 did so with a zero mm3 (the opaque copy
        // kernel of the layer below leaves it clean), so the kernel-level check starts clean.
        let capture = ints(get(&mm3, "capture"));
        assert_eq!(capture.len(), 28 * 5);
        assert!(capture.chunks(5).all(|e| e[4] <= 0), "{capture:?}");
        check_capture(
            include_str!("../../../../../reverse/evidence/cpu_blend_capture_game.tsv"),
            KernelBuild::Game,
        );
        // The diff report is recomputed from the TSV files it describes.
        let report = rows(include_str!(
            "../../../../../reverse/evidence/cpu_blend_grid_game_diff.flat.tsv"
        ));
        // (stem, SDK file, game file, compared columns — the game grid file carries nine more)
        let data = |text: &str, columns: usize| -> Vec<String> {
            text.lines()
                .filter(|l| {
                    !l.is_empty()
                        && !l.contains("\tx\t")
                        && !l.starts_with("mode\t")
                        && !l.starts_with("width\t")
                        && !l.starts_with("pair\t")
                })
                .map(|l| l.split('\t').take(columns).collect::<Vec<_>>().join("\t"))
                .collect()
        };
        for (stem, sdk_text, game_text, columns) in [
            (
                "cpu_blend_grid",
                include_str!("../../../../../reverse/evidence/cpu_blend_grid.tsv"),
                grid,
                10,
            ),
            (
                "cpu_blend_rows",
                include_str!("../../../../../reverse/evidence/cpu_blend_rows.tsv"),
                include_str!("../../../../../reverse/evidence/cpu_blend_rows_game.tsv"),
                17,
            ),
            (
                "cpu_blend_capture",
                include_str!("../../../../../reverse/evidence/cpu_blend_capture.tsv"),
                include_str!("../../../../../reverse/evidence/cpu_blend_capture_game.tsv"),
                17,
            ),
            (
                "cpu_blend_transition",
                include_str!("../../../../../reverse/evidence/cpu_blend_transition.tsv"),
                include_str!("../../../../../reverse/evidence/cpu_blend_transition_game.tsv"),
                4,
            ),
        ] {
            let (sdk, game) = (data(sdk_text, columns), data(game_text, columns));
            let identical = sdk.iter().zip(&game).filter(|(a, b)| a == b).count();
            let different = sdk.len().max(game.len()) - identical;
            assert_eq!(
                int(get(&report, &format!("{stem}.sdk_rows"))),
                sdk.len() as i64,
                "{stem}"
            );
            assert_eq!(
                int(get(&report, &format!("{stem}.game_rows"))),
                game.len() as i64,
                "{stem}"
            );
            assert_eq!(
                int(get(&report, &format!("{stem}.identical"))),
                identical as i64,
                "{stem}"
            );
            assert_eq!(
                int(get(&report, &format!("{stem}.different"))),
                different as i64,
                "{stem}"
            );
        }
        // Every differing cell is one of the two kernels that changed between the runtimes, and
        // the port models both sides of each difference.
        let differences = "cpu_blend_grid.first_differences";
        let mut shown = 0;
        for i in crate::test_evidence::children(&report, differences) {
            let sdk = ints(get(&report, &format!("{differences}.{i}.sdk")));
            let game = ints(get(&report, &format!("{differences}.{i}.game")));
            assert!(
                (game[0] == 0 && game[5] == 1) || (game[0] == 5 && game[3] == 256 && game[5] == 0),
                "unexpected game difference {game:?}"
            );
            assert_ne!(sdk, game);
            shown += 1;
        }
        assert_eq!(shown, 8, "the report lists its first eight differences");
    }

    /// `p1_math3d_and_blends_vectors_game.json` `cpu_compositor_blends` (the game build's CPU
    /// compositor on the six corpus blend modes across layer alpha, pixel alpha and flag7e): every
    /// row is the port's `KernelBuild::Game` kernel, and the SDK run's rows are `KernelBuild::Sdk`.
    /// The single differing leaf is the full-effect Screen pair — the 2014 kernel `0x4028c4`
    /// (`d·(s+1)>>8`) against 0.474's — which the two builds reproduce on either side.
    #[test]
    fn game_build_blend_modes_match_the_kernels_and_the_sdk_run() {
        use crate::test_evidence::{get, int, ints, rows};
        let game = rows(include_str!(
            "../../../../../reverse/evidence/p1_math3d_and_blends_vectors_game.flat.tsv"
        ));
        let sdk = rows(include_str!(
            "../../../../../reverse/evidence/p1_math3d_and_blends_vectors.flat.tsv"
        ));
        let diff = rows(include_str!(
            "../../../../../reverse/evidence/p1_math3d_and_blends_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "euphoria_hd_math3d.identical"), "true");
        assert_eq!(get(&diff, "cpu_compositor_blends.identical"), "false");
        assert_eq!(get(&diff, "differing_leaves"), "1");
        assert_eq!(
            get(&diff, "leaves.0.path"),
            "\"cpu_compositor_blends.mode5_screen.cases.0.rgba\""
        );
        let px = |v: Vec<i64>, alpha: u8| [v[0] as u8, v[1] as u8, v[2] as u8, alpha];
        let mut checked = 0;
        for (path, _) in &sdk {
            let Some(case) = path
                .strip_prefix("cpu_compositor_blends.")
                .and_then(|r| r.strip_suffix(".rgba"))
            else {
                continue;
            };
            let (label, idx) = case.rsplit_once(".cases.").unwrap();
            let base = format!("cpu_compositor_blends.{label}");
            let cbase = format!("{base}.cases.{idx}");
            let m = int(get(&sdk, &format!("{base}.mode"))) as i32;
            let dst = ints(get(&sdk, &format!("{base}.dst")));
            let src = ints(get(&sdk, &format!("{base}.src_rgb")));
            let (f7e, a, sa) = (
                int(get(&sdk, &format!("{cbase}.flag7e"))),
                int(get(&sdk, &format!("{cbase}.A"))),
                int(get(&sdk, &format!("{cbase}.sa"))),
            );
            let rgba = |e: &[(String, String)]| -> [u8; 4] {
                let v = ints(get(e, path));
                [v[0] as u8, v[1] as u8, v[2] as u8, v[3] as u8]
            };
            assert_eq!(
                blend(
                    px(dst.clone(), 255),
                    px(src.clone(), sa as u8),
                    mode(m),
                    a as i32,
                    f7e == 1,
                    KernelPath::Mmx,
                    &mut [0; 4],
                    KernelBuild::Game
                ),
                rgba(&game),
                "{path}"
            );
            assert_eq!(
                blend(
                    px(dst, 255),
                    px(src, sa as u8),
                    mode(m),
                    a as i32,
                    f7e == 1,
                    KernelPath::Mmx,
                    &mut [0; 4],
                    KernelBuild::Sdk
                ),
                rgba(&sdk),
                "{path}"
            );
            checked += 1;
        }
        assert_eq!(checked, 40);
    }

    /// Mirror of `blend_reference.py::check_rows`: the 7x5 probe through [`RowKernel`], i.e. the
    /// scalar head/tail pixels and the Screen pair carry included, on the 0.474 SDK runtime, and
    /// the SDK capture scenario through the same kernels.
    #[test]
    fn row_kernel_matches_0474_compositor_rows() {
        check_rows(
            include_str!("../../../../../reverse/evidence/cpu_blend_rows.tsv"),
            KernelBuild::Sdk,
            None,
        );
        check_capture(
            include_str!("../../../../../reverse/evidence/cpu_blend_capture.tsv"),
            KernelBuild::Sdk,
        );
    }

    /// `cpu_blend_capture{,_game}.tsv`: every cell (one row call of `width` pixels from offset 0)
    /// through [`RowKernel`], all four channels as the compositor leaves them in the window
    /// buffer. The job's first row starts from a clean `mm3`, which is what the recorded entry
    /// states of these cells amount to (`cpu_blend_mm3_game.json`).
    fn check_capture(text: &str, build: KernelBuild) {
        let mut cells: BTreeMap<(i32, i32, i32, i32), Vec<Vec<i32>>> = BTreeMap::new();
        for row in parse(text) {
            let [w, m, a, flag7e, x] = <[i32; 5]>::try_from(row[..5].to_vec()).unwrap();
            cells.entry((w, m, a, flag7e)).or_default().push(row);
            assert_eq!(x as usize, cells[&(w, m, a, flag7e)].len() - 1, "x order");
        }
        let mut checked = 0;
        for ((w, m, a, flag7e), pixels) in &cells {
            assert_eq!(pixels.len(), *w as usize);
            let mut kernel =
                RowKernel::new(mode(*m), *a as i16, *flag7e == 1, 0, *w as usize).with_build(build);
            for row in pixels {
                let px: Vec<u8> = row[5..13].iter().map(|v| *v as u8).collect();
                let want: Vec<u8> = row[13..17].iter().map(|v| *v as u8).collect();
                assert_eq!(
                    kernel.blend(
                        rgba(px[0..4].try_into().unwrap()),
                        rgba(px[4..8].try_into().unwrap())
                    ),
                    rgba(<[u8; 4]>::try_from(want).unwrap()),
                    "capture {row:?}"
                );
                checked += 1;
            }
        }
        assert_eq!(checked, 76);
    }

    /// `game = Some(mm3 evidence)`: the rows on the game build, each cell's first row call seeded
    /// with the recorded `mm3` entry state and the following rows of the job threaded from it.
    fn check_rows(text: &str, build: KernelBuild, mm3: Option<&[(String, String)]>) {
        use crate::test_evidence::{get, ints};
        let meta = include_str!("../../../../../reverse/evidence/cpu_blend_rows.json");
        let (group_w, src_w, src_x) = (7, 5, 1);
        assert!(meta.contains("\"group\":[7,5]") && meta.contains("\"src\":[5,4,1,1]"));
        let entries: BTreeMap<(i32, i32, i32), [u32; 4]> = match mm3 {
            Some(rows) => {
                let values = ints(get(rows, "rows"));
                assert_eq!(values.len(), 60 * 4);
                values
                    .chunks(4)
                    .map(|e| {
                        let ran = e[0] == 0 && e[2] == 1 && e[1] >= 256;
                        assert_eq!(e[3] >= 0, ran, "rows probe mm3 entries");
                        let v = if e[3] < 0 { 0 } else { e[3] as u32 };
                        (
                            (e[0] as i32, e[1] as i32, e[2] as i32),
                            rgba_mm3([
                                v & 0xff,
                                (v >> 8) & 0xff,
                                (v >> 16) & 0xff,
                                (v >> 24) & 0xff,
                            ]),
                        )
                    })
                    .collect()
            }
            None => BTreeMap::new(),
        };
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
            let mut mm3 = entries.get(&(*m, *a, *flag7e)).copied().unwrap_or([0; 4]);
            let uses_mm3 = build == KernelBuild::Game && *m == 0 && *flag7e == 1 && *a >= 256;
            for (y, pixels) in by_y {
                let mut pixels = pixels.clone();
                pixels.sort_by_key(|row| row[3]);
                let mut kernel = RowKernel::new(
                    mode(*m),
                    *a as i16,
                    *flag7e == 1,
                    ((*y * group_w + src_x) * 4) as usize,
                    src_w as usize,
                )
                .with_build(build)
                .with_mm3(mm3);
                for row in &pixels {
                    let px: Vec<u8> = row[5..13].iter().map(|v| *v as u8).collect();
                    let want: Vec<u8> = row[13..17].iter().map(|v| *v as u8).collect();
                    assert_eq!(
                        kernel.blend(
                            rgba(px[0..4].try_into().unwrap()),
                            rgba(px[4..8].try_into().unwrap())
                        ),
                        rgba(<[u8; 4]>::try_from(want).unwrap()),
                        "rows {row:?}"
                    );
                    checked += 1;
                }
                if uses_mm3 {
                    mm3 = kernel.mm3();
                }
            }
        }
        assert_eq!(checked, 1200);
    }
}
