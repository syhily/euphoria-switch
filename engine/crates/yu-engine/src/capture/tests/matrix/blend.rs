use super::*;

const MODES: [i64; 7] = [1, 2, 3, 5, 6, 7, 9];

/// One `kernel(dst_row, src_row, A, w * 4)` call of the game build's CPU compositor
/// (`RE-EUPHORIA.md §8.2.3`), written from the documented kernel formulas for the matrix model
/// only; it shares no code with the production kernels (`yu_gfx::surface::kernels`), and
/// [`job_matches_game_build_evidence`] runs it over the same game-build probes.
///
/// `A` is the raw layer alpha (`0..=256`; `0` schedules no job) and `pixel_alpha` the layer's
/// `img+0x7e` flag. A row starts with one scalar pixel when the Normal kernel's destination
/// pointer is not 8-byte aligned (`dst_offset` is its byte offset from the buffer base), then
/// runs MMX pairs, and ends with a scalar pixel when the width is odd; full-alpha Multiply runs
/// one pixel per iteration. The MMX loops keep register state across pixels: Screen carries the
/// previous pair's products, and the game build's per-pixel Normal kernel at `A >= 256` reads
/// `mm3`, which a job's row calls thread from one row to the next.
#[derive(Clone, Debug)]
pub(super) struct Job {
    mode: i64,
    alpha: i64,
    pixel_alpha: bool,
    width: usize,
    /// The row's first pixel is not 8-byte aligned: the Normal kernels start with a scalar pixel.
    misaligned: bool,
    /// Pixels blended so far.
    index: usize,
    screen: [[u32; 4]; 2],
    mm3: [u32; 4],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Path {
    Scalar,
    Mmx,
}

#[inline]
fn sat(value: i64) -> u8 {
    value.clamp(0, 255) as u8
}

/// `d + ((t - d) * eff >> 8)` with the engine's arithmetic shift.
#[inline]
fn lerp(d: i64, t: i64, eff: i64) -> i64 {
    d + ((t - d) * eff >> 8)
}

/// `pmulhuw`: the high 16 bits of an unsigned 16 x 16 product.
#[inline]
fn high(a: u64, b: u64) -> u64 {
    (a * b) >> 16
}

/// The 64K start-up tables, indexed `dst + (src << 8)`.
fn lookup(mode: i64, d: i64, s: i64) -> i64 {
    let product = d * s / 255;
    match mode {
        3 => product,
        4 => {
            if d == 0 {
                if s == 0 {
                    0
                } else {
                    255
                }
            } else {
                (s * 255 / d).min(255)
            }
        }
        5 => d + s - product,
        6 => d.max(s),
        7 => d.min(s),
        8 => (d - s).abs(),
        9 => d + s - 2 * product,
        _ => unreachable!("no table for mode {mode}"),
    }
}

/// Effective factor of the per-pixel kernels: `eff = ((sa+1)*A) >> 8`, or `sa+1` at full alpha.
#[inline]
fn pixel_eff(sa: i64, a: i64) -> i64 {
    if a >= 256 {
        sa + 1
    } else {
        ((sa + 1) * a) >> 8
    }
}

impl Job {
    pub(super) fn new(
        mode: i64,
        alpha: i64,
        pixel_alpha: bool,
        dst_offset: usize,
        width: usize,
    ) -> Self {
        Self {
            mode,
            alpha,
            pixel_alpha,
            width,
            misaligned: dst_offset % 8 != 0,
            index: 0,
            screen: [[0; 4]; 2],
            mm3: [0; 4],
        }
    }

    /// Starts the call with the previous row call's [`Job::mm3`].
    pub(super) fn with_mm3(mut self, mm3: [u32; 4]) -> Self {
        self.mm3 = mm3;
        self
    }

    /// `mm3` after the pixels blended so far.
    pub(super) fn mm3(&self) -> [u32; 4] {
        self.mm3
    }

    fn head(&self) -> bool {
        self.mode == 0 && self.misaligned
    }

    fn path(&self) -> Path {
        let head = usize::from(self.head());
        if self.index < head {
            return Path::Scalar;
        }
        if self.mode == 3 {
            return Path::Mmx;
        }
        let paired = self.width - head;
        if self.index - head < paired & !1 {
            Path::Mmx
        } else {
            Path::Scalar
        }
    }

    /// Screen on an opaque layer at full alpha, MMX loop (`0x402840`): the R word carries the low
    /// byte of the previous pair's G product and the B word that of its B product (the engine's
    /// `punpcklbw mm0, dst` interleave over its BGRA bytes).
    fn screen_full(&mut self, slot: usize, d: [i64; 4], s: [i64; 4]) -> [u8; 4] {
        let words = [
            ((d[0] << 8) as u64) | u64::from(self.screen[slot][1] & 0xff),
            (d[1] << 8) as u64,
            ((d[2] << 8) as u64) | u64::from(self.screen[slot][2] & 0xff),
            (d[3] << 8) as u64,
        ];
        let product =
            std::array::from_fn::<u32, 4, _>(|c| high(words[c], (s[c] + 1) as u64) as u32);
        let out = std::array::from_fn(|c| sat(d[c] + (s[c] - i64::from(product[c])).max(0)));
        self.screen[slot] = product;
        out
    }

    /// Blends the next pixel of the row.
    pub(super) fn blend(&mut self, dst: [u8; 4], src: [u8; 4]) -> [u8; 4] {
        let path = self.path();
        let slot = self.index.saturating_sub(usize::from(self.head())) % 2;
        self.index += 1;
        if self.alpha <= 0 {
            return dst;
        }
        let (d, s) = (dst.map(i64::from), src.map(i64::from));
        let (a, sa) = (self.alpha, s[3]);
        let full = a >= 256;
        let mmx = path == Path::Mmx;
        let mut out = dst;
        // The per-pixel kernels only touch B, G, R.
        let per_pixel = |eff: i64, t: [i64; 4], out: &mut [u8; 4]| {
            for c in 0..3 {
                out[c] = sat(lerp(d[c], t[c], eff));
            }
        };
        let all = |f: &dyn Fn(usize) -> i64, out: &mut [u8; 4]| {
            for c in 0..4 {
                out[c] = sat(f(c));
            }
        };
        match self.mode {
            0 if !self.pixel_alpha => {
                if full {
                    return src;
                }
                all(
                    &|c| {
                        if !mmx || a < 128 {
                            lerp(d[c], s[c], a)
                        } else if a == 128 {
                            (d[c] + s[c] + 1) >> 1
                        } else {
                            lerp(s[c], d[c], 256 - a)
                        }
                    },
                    &mut out,
                );
            }
            0 if mmx => {
                if full {
                    // `0x4020f8`: `punpcklbw mm3, mm0` interleaves the previous pixel's product
                    // bytes with this pixel's destination bytes, so the R word takes the low byte
                    // of the previous G product and the B word that of the previous B product.
                    let words = std::array::from_fn::<u64, 4, _>(|c| {
                        ((d[c] << 8) as u64) | u64::from(self.mm3[c])
                    });
                    let product = std::array::from_fn::<u32, 4, _>(|c| {
                        high(words[c], (256 - sa) as u64) as u32
                    });
                    self.mm3 = [
                        product[1] & 0xff,
                        product[2] >> 8,
                        product[2] & 0xff,
                        product[1] >> 8,
                    ];
                    return std::array::from_fn(|c| {
                        sat((s[c] * (sa + 1) >> 8) + i64::from(product[c]))
                    });
                }
                let e = ((a * sa) >> 8) as u64;
                return std::array::from_fn(|c| {
                    sat(high((s[c] as u64) << 8, e + 1) as i64
                        + high((d[c] as u64) << 8, (e ^ 0xff) + 1) as i64)
                });
            }
            0 => {
                let eff = if full {
                    sa + 1
                } else {
                    (((sa * a) >> 8) & 0xff) + 1
                };
                per_pixel(eff, s, &mut out);
            }
            1 => {
                let t = std::array::from_fn(|c| (d[c] + s[c]).min(255));
                if !self.pixel_alpha {
                    all(
                        &|c| {
                            if full {
                                d[c] + s[c]
                            } else if mmx {
                                d[c] + (s[c] * a >> 8)
                            } else {
                                lerp(d[c], t[c], a)
                            }
                        },
                        &mut out,
                    );
                } else {
                    per_pixel(pixel_eff(sa, a), t, &mut out);
                }
            }
            2 => {
                let t = std::array::from_fn(|c| (s[c] - d[c]).max(0));
                if !self.pixel_alpha {
                    all(&|c| lerp(d[c], t[c], if full { 256 } else { a }), &mut out);
                } else {
                    per_pixel(pixel_eff(sa, a), t, &mut out);
                }
            }
            3 => {
                let t = std::array::from_fn(|c| lookup(self.mode, d[c], s[c]));
                if !self.pixel_alpha {
                    if full {
                        all(
                            &|c| if mmx { (d[c] * (s[c] + 1)) >> 8 } else { t[c] },
                            &mut out,
                        );
                    } else {
                        all(&|c| lerp(d[c], t[c], a), &mut out);
                    }
                } else {
                    per_pixel(pixel_eff(sa, a), t, &mut out);
                }
            }
            5 => {
                let t = std::array::from_fn(|c| lookup(self.mode, d[c], s[c]));
                if !self.pixel_alpha {
                    if full {
                        if mmx {
                            return self.screen_full(slot, d, s);
                        }
                        for c in 0..4 {
                            out[c] = t[c] as u8;
                        }
                    } else {
                        all(&|c| lerp(d[c], t[c], a), &mut out);
                    }
                } else {
                    per_pixel(pixel_eff(sa, a), t, &mut out);
                }
            }
            4 | 6 | 7 | 8 | 9 => {
                let t = std::array::from_fn(|c| lookup(self.mode, d[c], s[c]));
                if !self.pixel_alpha {
                    all(
                        &|c| {
                            if full {
                                t[c]
                            } else if self.mode == 8 {
                                // `0x415acc` scales the delta through a 16-bit table: truncation
                                // toward zero, unlike the arithmetic shift of every other kernel.
                                d[c] + (t[c] - d[c]) * a / 256
                            } else {
                                lerp(d[c], t[c], a)
                            }
                        },
                        &mut out,
                    );
                } else {
                    per_pixel(pixel_eff(sa, a), t, &mut out);
                }
            }
            _ => unreachable!("every other mode maps to Normal"),
        }
        out
    }
}

#[derive(Clone, Copy)]
enum Source {
    Picture,
    Crop,
    Fill,
    Group,
}

impl Source {
    fn sequence(
        self,
        size: (usize, usize),
        mode: i64,
        alpha: i64,
        attrs: bool,
        rgb: u32,
    ) -> Vec<Step> {
        let screen = !matches!(self, Self::Group);
        let mut steps = if screen {
            vec![Canvas(0, size), Modify(0, Paint(1, !rgb, None))]
        } else {
            vec![Child(0, 0, 0, 0, true), Tint(0, !rgb)]
        };
        match self {
            Self::Picture | Self::Crop => {
                steps.push(Picture {
                    screen,
                    rgb,
                    x: 0,
                    y: 0,
                    z: 1,
                });
                if matches!(self, Self::Crop) {
                    steps.push(FreezePicture(true, Some([1, 0, 1, 1])));
                }
            }
            Self::Fill => steps.extend([ScreenTile(0, 0), Modify(1, Paint(3, rgb, None))]),
            Self::Group => steps.extend([
                NestedImage(false, rgb, 0, 0),
                PlaceGroup(false, 0, 0, 1, true),
            ]),
        }
        steps.push(if screen {
            Alpha(1, alpha)
        } else {
            GroupAlpha(false, alpha)
        });
        steps.push(Mode(screen, mode));
        if attrs {
            steps.push(Render);
        }
        if screen {
            steps.extend([ScreenCopy(attrs), End(1), End(0)]);
        } else {
            steps.extend([
                GroupCopy(3, attrs, None),
                Mode(false, 0),
                GroupCopy(1, false, None),
                DropGroup,
                End(1),
            ]);
        }
        steps
    }
}

pub(super) fn cases(runner: &mut Runner) {
    for mode in MODES {
        for source in [Source::Picture, Source::Crop, Source::Fill, Source::Group] {
            for alpha in [1, 128, 256] {
                for attrs in [false, true] {
                    let mut steps = source.sequence((3, 3), mode, alpha, attrs, 0x81dc328a);
                    steps.push(Render);
                    assert!(legal(&steps), "{steps:?}");
                    runner
                        .run((3, 3), 0, &steps)
                        .unwrap_or_else(|err| panic!("{steps:?}: {err:?}"));
                }
            }
        }
    }
}

pub(super) fn generate(rng: &mut Rng, size: (usize, usize), steps: &mut Vec<Step>) {
    for source in [
        [Source::Picture, Source::Crop, Source::Fill][rng.take(3)],
        Source::Group,
    ] {
        let mode = MODES[rng.take(MODES.len())];
        let alpha = 1 + rng.take(256) as i64;
        steps.extend(source.sequence(size, mode, alpha, rng.take(2) == 0, rng.next()));
        steps.extend([
            Create(2),
            consume_source(rng, size, 3, 2),
            Render,
            End(2),
            End(3),
        ]);
    }
}

#[test]
fn empty_multiply_group_does_not_clear_parent_alpha() {
    let mut runner = Runner::new(false);
    let mut gfx = GfxState::new(runner.table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    gfx.set_resident_assets(runner.soft.textures().resident_assets());
    runner.publish_bitmap(0x123456);
    for step in [
        Child(0, 0, 0, 0, true),
        Tint(0, 0x173651),
        NestedImage(false, 0x123456, 0, 0),
        PlaceGroup(false, 0, 0, 1, true),
        Mode(false, 3),
    ] {
        super::send_step(&mut gfx, &runner.table, 1, (3, 3), step);
    }
    gfx.consume_events(&[
        call(
            1,
            "CG",
            vec![
                arg(
                    &runner.table,
                    "CG",
                    "ID",
                    Value::Str(b"panel/sub/pic".to_vec()),
                ),
                arg(&runner.table, "CG", "E", Value::Int(0)),
            ],
        ),
        event(&runner.table, 1, GroupCopy(3, false, None)),
    ]);
    check_state(&gfx).unwrap();
    let mut capture = GfxCapture::new(empty_store(), SharedMem::new(Codec::Cp932));
    let result = capture.capture(&gfx, b"D").unwrap().unwrap();
    assert_eq!(&result.rgba[..4], &[0x17, 0x36, 0x51, 255]);
}

#[test]
fn fixed_blends_freeze_in_order() {
    cases(&mut Runner::new(false));
}

/// One row of a probe file: tab-separated integers after the header.
fn parse(text: &str) -> Vec<Vec<i64>> {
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

fn bytes(value: i64) -> [u32; 4] {
    // -1: the cell's kernel never runs 0x4020f8, so its entry state is unused. The recorded
    // register is the engine's BGRA byte order `[lo(pB), hi(pB), lo(pG), hi(pG)]`; the model's
    // pixels are RGBA, so the R word takes the recorded G byte and the B word the B byte.
    let value = if value < 0 { 0 } else { value as u32 };
    [
        (value >> 16) & 0xff,
        (value >> 8) & 0xff,
        value & 0xff,
        (value >> 24) & 0xff,
    ]
}

fn rgba(px: [u8; 4]) -> [u8; 4] {
    [px[2], px[1], px[0], px[3]]
}

fn uses_mm3(mode: i64, alpha: i64, pixel_alpha: bool) -> bool {
    mode == 0 && pixel_alpha && alpha >= 256
}

/// The model's row call against the game-build probes the production kernel is checked with
/// (`run_cpu_blend_grid.py --game`): the 23 040-cell grid (one MMX pixel of a 2x2 group per
/// cell, seeded with the recorded `mm3` entry state), the 7x5 group rows (scalar head/tail, pair
/// carry, `mm3` threaded through a job's rows) and the capture rows (one call of `width`
/// pixels from offset 0).
#[test]
fn job_matches_game_build_evidence() {
    use crate::test_evidence::{get, ints, rows};
    let mm3 = rows(include_str!(
        "../../../../../../../reverse/evidence/cpu_blend_mm3_game.flat.tsv"
    ));
    let entries = ints(get(&mm3, "grid"));
    assert_eq!(entries.len(), 23040 * 7);
    let mut checked = 0;
    for (row, entry) in parse(include_str!(
        "../../../../../../../reverse/evidence/cpu_blend_grid_game.tsv"
    ))
    .iter()
    .zip(entries.chunks(7))
    {
        let [m, dst, src, a, sa, flag7e, r, g, b, al] =
            <[i64; 10]>::try_from(row[..10].to_vec()).unwrap();
        assert_eq!(
            entry[..6],
            [m, dst, src, a, sa, flag7e],
            "mm3 entries follow the grid order"
        );
        let mut job = Job::new(m, a, flag7e == 1, 0, 2).with_mm3(bytes(entry[6]));
        assert_eq!(
            job.blend(
                [dst as u8, dst as u8, dst as u8, 255],
                [src as u8, src as u8, src as u8, sa as u8]
            ),
            [r as u8, g as u8, b as u8, al as u8],
            "game grid {row:?}"
        );
        checked += 1;
    }
    assert_eq!(checked, 23040);

    let row_entries = ints(get(&mm3, "rows"));
    assert_eq!(row_entries.len(), 60 * 4);
    let row_states: std::collections::BTreeMap<(i64, i64, i64), [u32; 4]> = row_entries
        .chunks(4)
        .map(|e| ((e[0], e[1], e[2]), bytes(e[3])))
        .collect();
    let mut cells: std::collections::BTreeMap<
        (i64, i64, i64),
        std::collections::BTreeMap<i64, Vec<Vec<i64>>>,
    > = Default::default();
    for row in parse(include_str!(
        "../../../../../../../reverse/evidence/cpu_blend_rows_game.tsv"
    )) {
        let [m, a, flag7e, _x, y] = <[i64; 5]>::try_from(row[..5].to_vec()).unwrap();
        let rows = cells
            .entry((m, a, flag7e))
            .or_default()
            .entry(y)
            .or_default();
        rows.push(row);
        rows.sort_by_key(|row| row[3]);
    }
    let mut checked = 0;
    for ((m, a, flag7e), by_y) in &cells {
        let mut state = row_states
            .get(&(*m, *a, *flag7e))
            .copied()
            .unwrap_or([0; 4]);
        for (y, pixels) in by_y {
            let mut job =
                Job::new(*m, *a, *flag7e == 1, ((*y * 7 + 1) * 4) as usize, 5).with_mm3(state);
            for row in pixels {
                let px: Vec<u8> = row[5..13].iter().map(|v| *v as u8).collect();
                let want: Vec<u8> = row[13..17].iter().map(|v| *v as u8).collect();
                assert_eq!(
                    job.blend(
                        rgba(px[0..4].try_into().unwrap()),
                        rgba(px[4..8].try_into().unwrap())
                    ),
                    rgba(<[u8; 4]>::try_from(want).unwrap()),
                    "game rows {row:?}"
                );
                checked += 1;
            }
            if uses_mm3(*m, *a, *flag7e == 1) {
                state = job.mm3();
            }
        }
    }
    assert_eq!(checked, 1200);

    let capture = ints(get(&mm3, "capture"));
    assert_eq!(capture.len(), 28 * 5);
    let mut capture_cells: std::collections::BTreeMap<(i64, i64, i64, i64), Vec<Vec<i64>>> =
        Default::default();
    for row in parse(include_str!(
        "../../../../../../../reverse/evidence/cpu_blend_capture_game.tsv"
    )) {
        let [w, m, a, flag7e, x] = <[i64; 5]>::try_from(row[..5].to_vec()).unwrap();
        let pixels = capture_cells.entry((w, m, a, flag7e)).or_default();
        assert_eq!(x as usize, pixels.len(), "x order");
        pixels.push(row);
    }
    let mut checked = 0;
    for ((w, m, a, flag7e), pixels) in &capture_cells {
        assert_eq!(pixels.len(), *w as usize);
        let mut job = Job::new(*m, *a, *flag7e == 1, 0, *w as usize);
        for row in pixels {
            let px: Vec<u8> = row[5..13].iter().map(|v| *v as u8).collect();
            let want: Vec<u8> = row[13..17].iter().map(|v| *v as u8).collect();
            assert_eq!(
                job.blend(
                    rgba(px[0..4].try_into().unwrap()),
                    rgba(px[4..8].try_into().unwrap())
                ),
                rgba(<[u8; 4]>::try_from(want).unwrap()),
                "game capture {row:?}"
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 76);
    // Every capture cell entered 0x4020f8 with a clean `mm3`.
    assert!(capture.chunks(5).all(|e| e[4] <= 0), "{capture:?}");
}

/// `empty_canvas_flag_vectors.json` (the real CG `FILE=''` path and the real compositor on both
/// builds): the engine leaves the transparency flag clear for a `FILE=''` canvas, so the
/// compositor draws it with job 0x65 — the per-pixel copy / layer-alpha blend that ignores the
/// pixel alpha. Pixel (0,0) `(128,128,128,0)` lands as opaque grey over a green background (A=256:
/// copied verbatim; A=128: `(64,192,64,128)`), while the same layer with the flag set takes job
/// 0x67 and leaves the background there (the 0.474 kernel leaves a ±1 residue, the 2014 one
/// none — the two differing leaves). The port keeps `alpha_aware` clear for `FILE=''` and its soft
/// renderer reproduces the 0x65 result.
#[test]
fn empty_canvas_composites_opaque_like_job_0x65() {
    use crate::test_evidence::{get, int, nested_u8, rows};
    let sdk = rows(include_str!(
        "../../../../../../../reverse/evidence/empty_canvas_flag_vectors.flat.tsv"
    ));
    let game = rows(include_str!(
        "../../../../../../../reverse/evidence/empty_canvas_flag_vectors_game.flat.tsv"
    ));
    for (path, value) in &sdk {
        if !path.starts_with("aware_flag_") {
            assert_eq!(get(&game, path), value, "{path}");
        }
    }
    let diff = rows(include_str!(
        "../../../../../../../reverse/evidence/empty_canvas_flag_vectors_game_diff.flat.tsv"
    ));
    assert_eq!(get(&diff, "differing_leaves"), "2");
    assert_eq!(get(&diff, "leaves.0.path"), "\"aware_flag_a256.pixels\"");
    assert_eq!(get(&diff, "leaves.1.path"), "\"aware_flag_a128.pixels\"");
    for (case, alpha, rest) in [
        ("engine_flag_a256", 256, [0, 0, 0, 255]),
        ("engine_flag_a128", 128, [0, 128, 0, 255]),
    ] {
        let base = format!("{case}.");
        assert_eq!(
            int(get(&sdk, &format!("{base}flag7e"))),
            0,
            "{case}: flag clear"
        );
        assert_eq!(nested_u8(get(&sdk, &format!("{base}canvas_wh"))), [2, 2]);
        assert_eq!(
            nested_u8(get(&sdk, &format!("{base}canvas_0_0"))),
            [128, 128, 128, 0]
        );
        assert_eq!(
            nested_u8(get(&sdk, &format!("{base}canvas_other"))),
            [0, 0, 0, 255]
        );
        let jobs = get(&sdk, &format!("{base}jobs"));
        assert!(
            jobs.contains(&format!("[\"0x65\",0,{alpha},\"L\"]")),
            "{case}: {jobs}"
        );
        let pixels = nested_u8(get(&sdk, &format!("{base}pixels")));
        let want = if alpha == 256 {
            [128, 128, 128, 0]
        } else {
            [64, 192, 64, 128]
        };
        assert_eq!(pixels[0..4], want, "{case}: pixel (0,0)");
        assert_eq!(pixels[4..8], rest, "{case}: pixel (1,0)");
    }
    assert!(get(&sdk, "aware_flag_a256.jobs").contains("\"0x67\""));
    assert_eq!(
        nested_u8(get(&sdk, "aware_flag_a256.pixels"))[0..4],
        [0, 254, 0, 254]
    );
    assert_eq!(
        nested_u8(get(&game, "aware_flag_a256.pixels"))[0..4],
        [0, 255, 0, 255]
    );

    // the port: the same scene through GfxState and the soft renderer
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(2, 2)));
    let cg = |args: Vec<(&str, Value)>| {
        call(
            1,
            "CG",
            args.into_iter()
                .map(|(k, v)| arg(&table, "CG", k, v))
                .collect(),
        )
    };
    let s = |b: &[u8]| Value::Str(b.to_vec());
    gfx.consume_events(&[cg(vec![
        ("ID", s(b"BG")),
        ("FILE", s(b"")),
        ("Z", Value::Int(0)),
        ("SX", Value::Int(2)),
        ("SY", Value::Int(2)),
    ])]);
    gfx.consume_events(&[call(
        1,
        "CGACT",
        vec![
            arg(&table, "CGACT", "ID", s(b"BG")),
            arg(&table, "CGACT", "SET", Value::Int(0x00ff00)),
            arg(&table, "CGACT", "RECTPAINT", Value::Int(1)),
        ],
    )]);
    gfx.consume_events(&[cg(vec![
        ("ID", s(b"L")),
        ("FILE", s(b"")),
        ("Z", Value::Int(1)),
        ("SX", Value::Int(2)),
        ("SY", Value::Int(2)),
        ("A", Value::Int(128)),
    ])]);
    gfx.consume_events(&[VmEvent::FrameEnd { frame: 1 }]);
    let layer = gfx
        .layer(&yu_gfx::LayerId::new(b":/W0/L".to_vec()))
        .unwrap();
    assert!(
        !layer.alpha_aware,
        "FILE='' keeps the transparency flag clear"
    );
    assert!(
        matches!(layer.texture, yu_gfx::TextureRef::Snapshot(_)),
        "the FILE='' fill is materialised as a frozen surface"
    );
    let mut runner = Runner::new(false);
    let out = runner.soft.render_frame(&gfx.frame());
    check_report(&out.report).unwrap();
    // the engine's job 0x65 blends all four bytes with the layer alpha, so the window buffer
    // keeps alpha 128 at (0,0); the soft screen surface presents RGB (its alpha is forced to 255),
    // so the RGB channels are what the screen render can be held to here — the alpha channel is
    // compared through the snapshot path (screen COPY2) in the capture tests
    let px = |i: usize| -> [u8; 4] { out.surface.rgba[i * 4..i * 4 + 4].try_into().unwrap() };
    assert_eq!(
        &px(0)[..3],
        &[64, 192, 64],
        "A=128: the grey lands with the layer alpha"
    );
    assert_eq!(&px(1)[..3], &[0, 128, 0], "A=128: the opaque black at 50%");
    // A=256: the canvas pixel is copied verbatim, alpha byte included
    gfx.consume_events(&[call(
        2,
        "CG",
        vec![
            arg(&table, "CG", "ID", s(b"L")),
            arg(&table, "CG", "A", Value::Int(256)),
        ],
    )]);
    gfx.consume_events(&[VmEvent::FrameEnd { frame: 2 }]);
    assert_eq!(
        gfx.layer(&yu_gfx::LayerId::new(b":/W0/L".to_vec()))
            .unwrap()
            .alpha,
        256
    );
    let mut runner = Runner::new(false);
    let out = runner.soft.render_frame(&gfx.frame());
    check_report(&out.report).unwrap();
    let px = |i: usize| -> [u8; 4] { out.surface.rgba[i * 4..i * 4 + 4].try_into().unwrap() };
    assert_eq!(
        &px(0)[..3],
        &[128, 128, 128],
        "A=256: job 0x65 copies the pixel"
    );
}
