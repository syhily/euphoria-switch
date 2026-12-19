use crate::matrix::Change::H;
use crate::matrix::Change::Invert;
use crate::matrix::Change::V;
use crate::matrix::Rect;
use crate::matrix::Step;
use crate::matrix::Step::Copy;
use crate::matrix::Step::Mask;
use crate::matrix::Step::Merge;
use crate::matrix::Step::Modify;
use crate::matrix::Step::Scale;

pub(super) struct Rng(pub(super) u64);
impl Rng {
    pub(super) fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 32) as u32
    }

    pub(super) fn take(&mut self, n: usize) -> usize {
        self.next() as usize % n
    }

    pub(super) fn rect(&mut self, (w, h): (usize, usize)) -> Rect {
        let mut axis = |n| {
            let a = self.take(n + 4) as i64 - 2;
            let b = self.take(n + 4) as i64 - 2;
            (a.min(b), a.max(b))
        };
        let (x, x2) = axis(w);
        let (y, y2) = axis(h);
        [x, y, x2, y2]
    }
}

pub(super) fn consume_source(rng: &mut Rng, size: (usize, usize), src: usize, dst: usize) -> Step {
    match rng.take(10) {
        0 => Modify(src, H),
        1 => Modify(src, V),
        2 => Modify(src, Invert),
        3 | 4 => Copy(src, dst, rng.take(2) == 0, Some(rng.rect(size))),
        5 | 6 => Merge(
            src,
            dst,
            rng.take(2) == 0,
            rng.take(5) as i64 - 2,
            rng.take(5) as i64 - 2,
        ),
        7 => Mask(src, src),
        _ => {
            let size = (1 + rng.take(7), 1 + rng.take(6));
            Scale(src, size, rng.take(2) == 0, None)
        }
    }
}
