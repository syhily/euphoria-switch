use super::*;

fn t1(d: i64, s: i64) -> i64 {
    d * s / 255
}

fn t2(a: i64, s: i64) -> i64 {
    if a == 0 {
        0
    } else {
        256 * s / a
    }
}

fn core(lower: &mut [u8], upper: &[u8], d: i64) {
    let u = i64::from(upper[3]);
    let alpha = (d + u - t1(d, u)) & 255;
    let weight = t2(alpha, u);
    for c in 0..3 {
        let old = i64::from(lower[c]);
        let delta = i64::from(upper[c]) - old;
        lower[c] = (old + ((delta * weight) >> 8)) as u8;
    }
    lower[3] = alpha as u8;
}

fn dual(lower: &mut [u8], upper: &[u8], src: i64, dst: i64) {
    let u = i64::from(upper[3]);
    let a1 = i64::from(lower[3]) * dst >> 8;
    let t = (u + 1) * a1 >> 8;
    let w = (u - t) * src >> 8;
    let alpha = (a1 + w) & 255;
    for c in 0..3 {
        let old = i64::from(lower[c]);
        let delta = ((i64::from(upper[c]) - old) * src) >> 8;
        lower[c] = (old + delta * u / (alpha + 1)) as u8;
    }
    lower[3] = alpha as u8;
}

fn blend(lower: &mut [u8], upper: &[u8], second: bool, src: i64, dst: i64) {
    if src == 256 {
        let d = if second {
            i64::from(lower[3]) * dst >> 8
        } else {
            i64::from(lower[3])
        };
        core(lower, upper, d);
    } else if second {
        dual(lower, upper, src, dst);
    } else {
        let u = i64::from(upper[3]);
        let d = i64::from(lower[3]);
        let w = (u - t1(d, u)) * src >> 8;
        let alpha = (d + w) & 255;
        let weight = t2(alpha, u) * src;
        for c in 0..3 {
            let old = i64::from(lower[c]);
            let delta = i64::from(upper[c]) - old;
            lower[c] = (old + ((delta * weight) >> 16)) as u8;
        }
        lower[3] = alpha as u8;
    }
}

impl Model {
    pub(super) fn merge(
        &mut self,
        src: usize,
        dst: usize,
        second: bool,
        dx: i64,
        dy: i64,
    ) -> Option<()> {
        let upper = self.layers[src].as_ref()?.clone();
        let lower = self.layers[dst].as_mut()?;
        let (sw, sh) = self.sizes[src];
        let (dw, _) = self.sizes[dst];
        for (i, px) in lower.chunks_exact_mut(4).enumerate() {
            let x = (i % dw) as i64 - dx;
            let y = (i / dw) as i64 - dy;
            if (0..sw as i64).contains(&x) && (0..sh as i64).contains(&y) {
                let offset = (y as usize * sw + x as usize) * 4;
                blend(
                    px,
                    &upper[offset..offset + 4],
                    second,
                    self.alpha[src],
                    self.alpha[dst],
                );
            }
        }
        Some(())
    }
}

fn rgba(text: &str) -> [u8; 4] {
    text.trim_matches(|c| c == '(' || c == ')')
        .split(", ")
        .map(|v| v.parse().unwrap())
        .collect::<Vec<_>>()
        .try_into()
        .unwrap()
}

/// The official pixel of one `reverse/evidence/merge_golden_full.tsv` row, addressed by kernel
/// and inputs (every kernel the MERGE / MERGE2 dispatch can select, run on the real SDK code).
fn golden(kernel: &str, dst: [u8; 4], src: [u8; 4], d: i64, s: i64) -> [u8; 4] {
    let text = |px: [u8; 4]| format!("({})", px.map(|b| b.to_string()).join(", "));
    let evidence = include_str!("../../../../../../../reverse/evidence/merge_golden_full.tsv");
    let line = evidence
        .lines()
        .skip(1)
        .find(|line| {
            let mut f = line.split('\t');
            f.next() == Some(kernel)
                && f.next().is_some()
                && f.next() == Some(text(dst).as_str())
                && f.next() == Some(text(src).as_str())
                && f.next() == Some(d.to_string().as_str())
                && f.next() == Some(s.to_string().as_str())
        })
        .unwrap_or_else(|| panic!("no {kernel} row for dst={dst:?} src={src:?} D={d} S={s}"));
    rgba(line.split('\t').nth(6).unwrap())
}

/// The dispatch cases of RE-EUPHORIA.md §7.5, each read from the golden rows: MERGE with an
/// opaque source, a half-transparent source, an opaque pair and a source alpha of 200; MERGE2
/// with an opaque source, S = 128 / D = 128, S = 1, and a transparent source onto D = 128.
#[test]
fn reverse_engineered_merge_vectors() {
    for (second, src, dst, initial, upper) in [
        (false, 256, 256, [50, 60, 70, 0], [200, 100, 50, 1]),
        (false, 256, 256, [50, 60, 70, 128], [200, 100, 50, 128]),
        (false, 256, 256, [50, 60, 70, 255], [200, 100, 50, 255]),
        (false, 200, 256, [50, 60, 70, 0], [200, 100, 50, 2]),
        (true, 256, 256, [50, 60, 70, 0], [200, 100, 50, 1]),
        (true, 256, 256, [50, 60, 70, 255], [200, 100, 50, 255]),
        (true, 128, 128, [50, 60, 70, 128], [200, 100, 50, 128]),
        (true, 1, 256, [50, 60, 70, 0], [200, 100, 50, 100]),
    ] {
        let kernel = match (second, src, dst) {
            (false, 256, _) => "0x4025e4",
            (false, _, _) => "0x402514",
            (true, 256, _) => "0x402444",
            (true, _, _) => "0x402340",
        };
        let expected = golden(kernel, initial, upper, dst, src);
        let mut lower = initial;
        blend(&mut lower, &upper, second, src, dst);
        assert_eq!(lower, expected, "second={second} S={src} D={dst}");
    }
}

/// `reverse/evidence/merge_overflow_vectors.json` `dual_probe` and the golden MERGE2-dual row:
/// the dual-alpha kernel called directly at D = S = 256 is not what the opaque-source dispatch
/// produces (`0x402444`).
#[test]
fn direct_dual_alpha_probe_is_not_the_opaque_source_dispatch() {
    let overflow =
        include_str!("../../../../../../../reverse/evidence/merge_overflow_vectors.flat.tsv");
    let probe = overflow
        .lines()
        .find_map(|l| l.strip_prefix("dual_probe\t"))
        .unwrap_or_else(|| panic!("dual_probe row"));
    let probe: Vec<i64> = probe
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(|v| v.parse().unwrap())
        .collect();
    let mut probe_px = [0u8; 4];
    for (slot, v) in probe_px.iter_mut().zip(probe) {
        *slot = u8::try_from(v).unwrap();
    }
    assert_eq!(probe_px, [199, 99, 51, 255], "0x402340 direct, D = S = 256");
    for (initial, upper, kernel) in [
        ([50, 60, 70, 255], [200, 100, 50, 255], "0x402340"),
        ([50, 60, 70, 0], [200, 100, 50, 2], "0x402340"),
    ] {
        let expected = golden(kernel, initial, upper, 256, 256);
        let mut lower = initial;
        dual(&mut lower, &upper, 256, 256);
        assert_eq!(lower, expected, "{kernel} direct");
    }
    let mut lower = [50, 60, 70, 255];
    blend(&mut lower, &[200, 100, 50, 255], true, 256, 256);
    assert_eq!(lower, [200, 100, 50, 255], "the dispatch takes 0x402444");
}

pub(super) const GLYPH_ALPHA: [i64; 11] = [0, 1, 2, 63, 64, 127, 128, 129, 254, 255, 256];

pub(super) fn glyph_cases(runner: &mut Runner) {
    let size = (3, 3);
    for src in GLYPH_ALPHA {
        for dst in GLYPH_ALPHA {
            for second in [false, true] {
                for text in [false, true] {
                    let mut steps = vec![
                        Create(0),
                        Copy(0, 1, false, Some([1, 0, 2, 1])),
                        Show(1, false),
                        End(0),
                        CellTint(1, 0xff8040),
                        Alpha(1, src),
                        Canvas(0, size),
                    ];
                    if text {
                        steps.extend([
                            Modify(0, Paint(3, 0x823591ec, None)),
                            Text(0, b'A', 0, 0),
                            Copy(0, 3, true, None),
                        ]);
                    }
                    steps.extend([
                        Alpha(0, dst),
                        Render,
                        CellDraw(1, 0, second, 0, 0),
                        Copy(0, 2, false, None),
                        End(1),
                    ]);
                    if text {
                        steps.push(Text(0, b'B', 1, 1));
                    }
                    steps.extend([Render, End(0), End(2)]);
                    if text {
                        steps.push(End(3));
                    }
                    steps.push(Render);
                    runner
                        .run_stream(
                            size,
                            42,
                            steps.iter().copied(),
                            |runner, frame, model, gfx| {
                                if model.layers.iter().all(Option::is_none) {
                                    assert!(
                                        frame.frozen_pixels.is_empty(),
                                        "retained glyph versions: {steps:?}"
                                    );
                                }
                                runner.render(frame, model, gfx)
                            },
                        )
                        .unwrap_or_else(|e| panic!("{steps:?}: {e:?}"));
                }
            }
        }
    }
}

#[test]
fn glyph_layer_alpha() {
    glyph_cases(&mut Runner::new(false));
}

pub(super) fn cases(runner: &mut Runner) {
    for size in SIZES {
        for second in [false, true] {
            for (dx, dy) in [(0, 0), (-1, 1), (1, -1), (size.0 as i64, 0)] {
                for (src, setup) in [
                    (0, vec![Create(0)]),
                    (
                        0,
                        vec![Canvas(0, size), Modify(0, Paint(3, 0x7fcb3146, None))],
                    ),
                    (1, vec![Create(0), Copy(0, 1, true, None), End(0)]),
                    (
                        1,
                        vec![Create(0), Copy(0, 1, false, Some([1, 0, 2, 2])), End(0)],
                    ),
                ] {
                    for target in [
                        vec![Create(2)],
                        vec![Canvas(2, size), Modify(2, Paint(3, 0x401a7cf2, None))],
                        vec![Copy(src, 2, true, None)],
                        vec![Copy(src, 2, false, Some([0, 1, 2, 2]))],
                    ] {
                        for cross in [false, true] {
                            for visible in [false, true] {
                                let mut steps = setup.clone();
                                steps.extend_from_slice(&target);
                                steps.extend([
                                    Copy(2, 3, false, None),
                                    Show(src, visible),
                                    Show(2, !visible),
                                ]);
                                if cross {
                                    steps.push(Render);
                                }
                                steps.extend([
                                    Merge(src, 2, second, dx, dy),
                                    Render,
                                    Alpha(src, 129),
                                    Alpha(2, 63),
                                    Merge(src, 2, second, dx, dy),
                                    End(src),
                                    Render,
                                    Merge(2, 2, second, 1, 0),
                                    Render,
                                ]);
                                if let Err((n, err)) = runner.run(size, 42, &steps) {
                                    panic!("size={size:?} step={n} {err:?} trace={steps:?}");
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
