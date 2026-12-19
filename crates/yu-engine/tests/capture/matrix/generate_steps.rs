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
use crate::matrix::Step::Rotate;
use crate::matrix::Step::Scale;
use crate::matrix::Step::ScaleTo;
use crate::matrix::Step::Show;
use crate::matrix::Step::Swap;
use crate::matrix::legal_steps::legal;
use crate::matrix::mix_source::source_mix;
use crate::matrix::rng::Rng;

pub(super) fn generate(seed: u64, size: (usize, usize)) -> Vec<Step> {
    let mut rng = Rng(seed);
    let mut steps = vec![
        Create(0),
        Copy(0, 1, true, None),
        Copy(0, 2, false, Some(rng.rect(size))),
        Copy(1, 3, false, None),
    ];
    for _ in 0..(8 + rng.take(17)) {
        let a = 1 + rng.take(3);
        let b = 1 + rng.take(3);
        let step = match rng.take(15) {
            13 => Scale(a, (1 + rng.take(8), 1 + rng.take(7)), rng.take(2) == 0, None),
            14 => Scale(0, (1 + rng.take(8), 1 + rng.take(7)), rng.take(2) == 0, None),
            0 => Modify(a, H),
            1 => Modify(a, V),
            2 => Modify(a, Invert),
            3..=5 => Modify(a, Paint(1 + rng.take(3) as u8, rng.next(), Some(rng.rect(size)))),
            6 => Copy(a, b, true, None),
            7 => Copy(a, b, false, Some(rng.rect(size))),
            8 if a != b => Swap(a, b),
            9 => Show(a, rng.take(2) == 0),
            10 => {
                steps.extend([End(0), Create(0)]);
                Copy(0, b, false, None)
            }
            11 => {
                steps.push(End(a));
                Copy(0, a, true, Some(rng.rect(size)))
            }
            _ => Render,
        };
        steps.push(step);
    }
    for _ in 0..2 {
        steps.push(Rotate(1 + rng.take(3), [0, 180, -45][rng.take(3)]));
    }
    steps.push(Render);
    if rng.take(2) == 0 {
        steps.extend([End(0), Canvas(0, size), Modify(0, Paint(3, 0x823591ec, None))]);
    }
    for _ in 0..3 {
        let dst = 1 + rng.take(3);
        let rect = (rng.take(4) != 0).then(|| rng.rect(size));
        let paint = Paint(1 + rng.take(3) as u8, rng.next(), rect);
        steps.extend([Modify(0, paint), Copy(0, dst, false, None)]);
        steps.push(Modify(0, [H, V, Invert][rng.take(3)]));
        steps.push(Copy(0, dst, rng.take(2) == 0, Some(rng.rect(size))));
    }
    let target = rng.take(4);
    let scaled = (1 + rng.take(8), 1 + rng.take(7));
    steps.push(Scale(target, scaled, rng.take(2) == 0, Some(rng.rect(size))));
    steps.push(Copy(target, 1 + rng.take(3), false, None));
    let dst = 1 + rng.take(3);
    let rect = (rng.take(2) == 0).then(|| rng.rect(size));
    steps.extend([
        ScaleTo(0, dst, (1 + rng.take(8), 1 + rng.take(7)), rng.take(2) == 0, rect),
        Alpha(0, rng.take(257) as i64),
        Alpha(dst, rng.take(257) as i64),
        Merge(0, dst, rng.take(2) == 0, rng.take(7) as i64 - 3, rng.take(7) as i64 - 3),
        Merge(dst, dst, rng.take(2) == 0, 1, -1),
        Copy(dst, 0, false, Some(rng.rect(size))),
        Modify(0, Invert),
        Mask(0, 0),
        End(0),
        Alpha(0, 0),
        Show(0, false),
        Render,
        End(1),
        End(2),
        End(3),
    ]);
    steps.extend(source_mix(&mut rng, size));
    steps
}

pub(super) fn minimize(mut steps: Vec<Step>, mut reproduces: impl FnMut(&[Step]) -> bool) -> Vec<Step> {
    let mut span = steps.len() / 2;
    while span > 0 {
        let mut i = 0;
        while i + span <= steps.len() {
            let mut shorter = steps.clone();
            shorter.drain(i..i + span);
            if legal(&shorter) && reproduces(&shorter) {
                steps = shorter;
                i = 0;
            } else {
                i += 1;
            }
        }
        span /= 2;
    }
    steps
}
