use std::collections::BTreeSet;

use crate::matrix::Change::H;
use crate::matrix::Change::Invert;
use crate::matrix::Change::Paint;
use crate::matrix::Change::V;
use crate::matrix::Step;
use crate::matrix::Step::Alpha;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::Copy;
use crate::matrix::Step::Create;
use crate::matrix::Step::End;
use crate::matrix::Step::Mask;
use crate::matrix::Step::Merge;
use crate::matrix::Step::Modify;
use crate::matrix::Step::Render;
use crate::matrix::Step::Scale;
use crate::matrix::Step::ScaleTo;
use crate::matrix::Step::Show;
use crate::matrix::Step::Swap;
use crate::matrix::campaign;
use crate::matrix::legal_steps::legal;
use crate::matrix::runner::Runner;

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
    pub(super) fn check(&self) {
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

pub(super) const SIZE: (usize, usize) = (3, 3);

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
    pub(super) fn bind(mut self, op: Name, a: usize, b: usize) -> Option<(Self, Step)> {
        use Slot::Blank;
        use Slot::Free;
        use Slot::Ready;

        let slot = self.slots[a];
        let step = match op {
            "FRAME" => return Some((self, Render)),
            "CG" | "CANVAS" if slot == Free => {
                self.slots[a] = if op == "CG" { Ready } else { Blank };
                if op == "CG" { Create(a) } else { Canvas(a, SIZE) }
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
                return Some((self, Copy(a, b, op == "COPY", (op == "COPY2").then_some([1, 0, 2, 2]))));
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

    pub(super) fn search(self, ops: &[Name], steps: &mut Vec<Step>) -> bool {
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

pub(super) fn exhaust(gpu: bool) {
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
