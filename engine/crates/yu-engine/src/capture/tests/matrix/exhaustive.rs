use super::*;
use std::collections::BTreeSet;

type Name = &'static str;
const CLASSES: &[Name] = &[
    "CG",
    "CANVAS",
    "CGEND",
    "SHOW",
    "HIDE",
    "COPY",
    "COPY2",
    "SWAP2",
    "SIZE",
    "SIZE2",
    "SIZE_TO",
    "SIZE2_TO",
    "HORIZONTAL",
    "VERTICAL",
    "REVERSE",
    "RECTPAINT",
    "RECTPAINT2",
    "RECTPAINT3",
    "ALPHA",
    "MERGE",
    "MERGE2",
    "MID",
    "FRAME",
];

#[derive(Default)]
struct Coverage {
    pairs: BTreeSet<[Name; 2]>,
    triples: BTreeSet<[Name; 3]>,
}

impl Coverage {
    fn check(&self) {
        let mut missing = Vec::new();
        for &a in CLASSES {
            for &b in CLASSES {
                if !self.pairs.contains(&[a, b]) {
                    missing.push(format!("{a} {b}"));
                }
                for &c in CLASSES {
                    if !self.triples.contains(&[a, b, c]) {
                        missing.push(format!("{a} {b} {c}"));
                    }
                }
            }
        }
        eprintln!(
            "matrix: pairs={}/{} triples={}/{} missing={}",
            self.pairs.len(),
            CLASSES.len().pow(2),
            self.triples.len(),
            CLASSES.len().pow(3),
            missing.len()
        );
        assert!(missing.is_empty(), "missing: {missing:?}");
    }
}

const SIZE: (usize, usize) = (3, 3);

#[derive(Clone, Copy, PartialEq)]
enum Slot {
    Free,
    Blank,
    Ready,
}

#[derive(Clone, Copy)]
struct State {
    slots: [Slot; 4],
    focus: usize,
}

impl State {
    fn bind(mut self, op: Name, a: usize, b: usize) -> Option<(Self, Step)> {
        use Slot::*;
        let slot = self.slots[a];
        let step = match op {
            "FRAME" => return Some((self, Render)),
            "CG" | "CANVAS" if slot == Free => {
                self.slots[a] = if op == "CG" { Ready } else { Blank };
                if op == "CG" {
                    Create(a)
                } else {
                    Canvas(a, SIZE)
                }
            }
            _ if slot == Free => return None,
            "CGEND" => {
                self.slots[a] = Free;
                End(a)
            }
            "SHOW" | "HIDE" => Show(a, op == "SHOW"),
            "ALPHA" => Alpha(a, 127),
            "MID" if slot == Ready => Mask(a, a),
            "MERGE" | "MERGE2" if slot == Ready && self.slots[b] == Ready => {
                self.focus = b;
                return Some((self, Merge(a, b, op == "MERGE2", -1, 1)));
            }
            "RECTPAINT" | "RECTPAINT2" | "RECTPAINT3" => {
                self.slots[a] = Ready;
                let mode = match op {
                    "RECTPAINT" => 1,
                    "RECTPAINT2" => 2,
                    _ => 3,
                };
                Modify(a, Paint(mode, 0x7f18f042, None))
            }
            _ if slot == Blank => return None,
            "COPY" | "COPY2" if a != b => {
                self.slots[b] = Ready;
                self.focus = b;
                return Some((
                    self,
                    Copy(a, b, op == "COPY", (op == "COPY2").then_some([1, 0, 2, 2])),
                ));
            }
            "SWAP2" if a != b && self.slots[b] == Ready => Swap(a, b),
            "SIZE" | "SIZE2" => Scale(a, (4, 2), op == "SIZE2", None),
            "SIZE_TO" | "SIZE2_TO" if a != b => {
                self.slots[b] = Ready;
                self.focus = b;
                return Some((self, ScaleTo(a, b, (4, 2), op == "SIZE2_TO", None)));
            }
            "HORIZONTAL" => Modify(a, H),
            "VERTICAL" => Modify(a, V),
            "REVERSE" => Modify(a, Invert),
            _ => return None,
        };
        self.focus = a;
        Some((self, step))
    }

    fn search(self, ops: &[Name], steps: &mut Vec<Step>) -> bool {
        let Some((&op, tail)) = ops.split_first() else {
            return true;
        };
        for offset in 0..4 {
            let a = (self.focus + offset) % 4;
            let choices = if matches!(
                op,
                "COPY" | "COPY2" | "SWAP2" | "SIZE_TO" | "SIZE2_TO" | "MERGE" | "MERGE2"
            ) {
                3
            } else {
                1
            };
            for delta in 1..=choices {
                if let Some((next, step)) = self.bind(op, a, (a + delta) % 4) {
                    steps.push(step);
                    if next.search(tail, steps) {
                        return true;
                    }
                    steps.pop();
                }
            }
        }
        false
    }
}

fn exercise(runner: &mut Runner, stats: &mut campaign::Stats, ops: &[Name]) {
    for count in [2, 1, 3, 0, 4] {
        let mut state = State {
            slots: [Slot::Free; 4],
            focus: 0,
        };
        state.slots[..count].fill(Slot::Ready);
        let mut steps: Vec<_> = (0..count).map(Create).collect();
        if !state.search(ops, &mut steps) {
            continue;
        }
        assert!(legal(&steps));
        steps.push(Render);
        if let Err((index, err)) = runner.run(SIZE, 42, &steps) {
            panic!("ops={ops:?} step={index} {err:?} trace={steps:?}");
        }
        stats.record(&steps[count..steps.len() - 1]);
        return;
    }
    panic!("no legal binding: {ops:?}");
}

fn exhaust(gpu: bool) {
    let mut runner = Runner::new(gpu);
    let mut stats = campaign::Stats::default();
    for &a in CLASSES {
        for &b in CLASSES {
            exercise(&mut runner, &mut stats, &[a, b]);
        }
    }
    let pairs = stats.pairs.into_keys().collect();
    let mut stats = campaign::Stats::default();
    for &a in CLASSES {
        for &b in CLASSES {
            for &c in CLASSES {
                exercise(&mut runner, &mut stats, &[a, b, c]);
            }
        }
    }
    Coverage {
        pairs,
        triples: stats.triples.into_keys().collect(),
    }
    .check();
}

#[test]
fn all_ordered_pairs_and_triples() {
    exhaust(false);
}

#[test]
#[ignore = "requires a GPU adapter"]
fn gpu_ordered_pairs_and_triples() {
    exhaust(true);
}

const ALPHAS: [i64; 11] = [0, 1, 2, 63, 64, 127, 128, 129, 254, 255, 256];

fn alpha_boundaries(gpu: bool) {
    let table = screen_copy_table();
    let mut config = GfxConfig::new(Viewport::new(1, 1));
    config.clear = yu_gfx::Clear::explicit([0, 0, 0, 255]);
    let mut gfx = GfxState::new(table.clone(), config);
    let mut runner = Runner::new(gpu);
    let cg = |key, value| arg(&table, "CG", key, value);
    for (index, alpha) in ALPHAS.into_iter().enumerate() {
        let frame = index as u64 + 1;
        gfx.consume_events(&[
            VmEvent::FrameStart { frame },
            event(&table, frame, Canvas(0, (1, 1))),
            event(&table, frame, Modify(0, Paint(1, 0xffffff, None))),
            call(
                frame,
                "CG",
                vec![
                    cg("ID", Value::Str(b"A".to_vec())),
                    cg("A", Value::Int(alpha)),
                ],
            ),
            VmEvent::FrameEnd { frame },
        ]);
        check_state(&gfx).unwrap();
        let id = yu_gfx::path::normalize(b"A", None, false).path;
        assert_eq!(i64::from(gfx.layer(&id).unwrap().alpha), alpha);
        // Software: the empty-file canvas carries the transparency flag, so a painted pixel
        // takes the 0.474 per-pixel Normal kernel on a one-pixel row (scalar path,
        // RE-EUPHORIA.md §8.2.3): `dst + ((src - dst) * eff >> 8)` with `eff = ((255 * A) >> 8) + 1`,
        // so A = 1 leaves black black and A = 255 gives 254.
        let expected_soft = yu_gfx::surface::kernels::RowKernel::new(
            yu_gfx::BlendMode::Normal,
            alpha as i16,
            true,
            0,
            1,
        )
        .blend([0, 0, 0, 255], [255, 255, 255, 255]);
        // The model's own row call agrees with the production kernel here.
        let expected_model =
            blend::Job::new(0, alpha, true, 0, 1).blend([0, 0, 0, 255], [255, 255, 255, 255]);
        assert_eq!(expected_model, expected_soft, "model A={alpha}");
        let snapshot = gfx.frame();
        let out = runner.soft.render_frame(&snapshot);
        check_report(&out.report).unwrap();
        assert_eq!(out.surface.rgba, expected_soft, "software A={alpha}");
        if let Some(gpu) = &mut runner.gpu {
            let out = gpu.render_frame(&snapshot).unwrap();
            check_report(&out.report).unwrap();
            // GPU: the empty-file canvas keeps `alpha_aware` clear, so the layer takes the
            // fixed-function Quad pipeline (blend Normal = SRCBLEND SRCALPHA, DESTBLEND
            // INVSRCALPHA on both color and alpha; RE-EUPHORIA.md §15). Its fragment alpha is
            // `a = clamp(A, 0, 255) / 255`, so color = `texel.rgb * a` (one level above the soft
            // CPU kernel's `A - 1` for `A > 0`) and alpha = `a * a + 1 * (1 - a)` = `1 - a + a^2`
            // — the documented structural GPU deviation of the alpha channel from the soft
            // kernel's `dst_alpha` (255).
            let a = (alpha.clamp(0, 255) as f64) / 255.0;
            let expected_rgb = (a * 255.0).round() as u8;
            let expected_alpha = (255.0 * (1.0 - a + a * a)).round() as u8;
            for c in 0..3 {
                assert_eq!(
                    out.surface.rgba[c], expected_rgb,
                    "GPU A={alpha} color: {:?}",
                    out.surface.rgba
                );
            }
            assert!(
                out.surface.rgba[3].abs_diff(expected_alpha) <= 1,
                "GPU A={alpha} alpha: {:?} vs {expected_alpha}",
                out.surface.rgba
            );
        }
    }
}

#[test]
fn layer_alpha_boundaries() {
    alpha_boundaries(false);
}

#[test]
#[ignore = "requires a GPU adapter"]
fn gpu_layer_alpha_boundaries() {
    alpha_boundaries(true);
}

fn intervals(n: usize) -> Vec<(i64, i64)> {
    let n = n as i64;
    let edges = [-1, 0, 1, n - 1, n, n + 1];
    let mut spans = Vec::new();
    for (i, &lo) in edges.iter().enumerate() {
        for &hi in &edges[i..] {
            spans.push((lo, hi));
        }
    }
    spans
}

fn pixel_boundaries(gpu: bool) {
    let mut runner = Runner::new(gpu);
    let mut rectangles = 0;
    for size in SIZES {
        for (x, x2) in intervals(size.0) {
            for (y, y2) in intervals(size.1) {
                let rect = Some([x, y, x2, y2]);
                let steps = [
                    Create(0),
                    Copy(0, 1, true, rect),
                    Copy(0, 2, false, rect),
                    Modify(0, Paint(1, 0xff00ff, rect)),
                    Modify(0, Paint(2, 1, rect)),
                    Modify(0, Paint(3, 0x0017ac42, rect)),
                    Render,
                ];
                if let Err((index, err)) = runner.run(size, 42, &steps) {
                    panic!("size={size:?} rect={rect:?} step={index} {err:?}");
                }
                rectangles += 1;
            }
        }
    }
    assert_eq!(rectangles, 21 * 21 * SIZES.len());
    let mut colors = 0;
    for rgb in [0, 0xffffff, 0xff0000, 0x00ff00, 0x0000ff, 0x17ac42] {
        for alpha in ALPHAS {
            let steps = [
                Create(0),
                Modify(0, Paint(3, ((alpha.min(255) as u32) << 24) | rgb, None)),
                Copy(0, 1, false, None),
                Modify(0, Paint(2, (alpha as u32 + 127) & 255, None)),
                Modify(0, Paint(2, alpha as u32, None)),
                Render,
            ];
            if let Err((index, err)) = runner.run(SIZE, 42, &steps) {
                panic!("rgb={rgb:#08x} alpha={alpha} step={index} {err:?}");
            }
            colors += 1;
        }
    }
    eprintln!("matrix: rectangles={rectangles} colors={colors}");
}

#[test]
fn clipped_rectangles_and_channel_extremes() {
    pixel_boundaries(false);
}

#[test]
#[ignore = "requires a GPU adapter"]
fn gpu_clipped_rectangles_and_channel_extremes() {
    pixel_boundaries(true);
}
