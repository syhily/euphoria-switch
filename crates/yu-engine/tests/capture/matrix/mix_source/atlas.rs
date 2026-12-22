use crate::matrix::Change::Paint;
use crate::matrix::Step;
use crate::matrix::Step::BitmapAtlas;
use crate::matrix::Step::BitmapDraw;
use crate::matrix::Step::BitmapEnd;
use crate::matrix::Step::BitmapTint;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::CellDraw;
use crate::matrix::Step::CellTint;
use crate::matrix::Step::ColdBitmapAtlas;
use crate::matrix::Step::ColdCellCopy;
use crate::matrix::Step::Copy;
use crate::matrix::Step::Create;
use crate::matrix::Step::End;
use crate::matrix::Step::Modify;
use crate::matrix::Step::Render;
use crate::matrix::Step::Scale;
use crate::matrix::Step::Show;
use crate::matrix::rng::Rng;
use crate::matrix::rng::consume_source;

pub(super) fn atlas_mix(rng: &mut Rng, size: (usize, usize), steps: &mut Vec<Step>) {
    let (w, h) = size;
    let (x, y) = (rng.take(w + 1) as i64 - 1, rng.take(h + 1) as i64 - 1);
    let color = rng.next();
    let gain = rng.next() & 0xffffff;
    steps.extend([
        Canvas(0, size),
        Modify(0, Paint(3, rng.next(), None)),
        BitmapAtlas(color),
        BitmapTint(gain),
        BitmapDraw(0, x, y, rng.take(2) == 0),
        Copy(0, 1, rng.take(2) == 0, None),
        BitmapAtlas(!color),
        BitmapTint(rng.next() & 0xffffff),
    ]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    steps.extend([
        BitmapDraw(0, x, y, rng.take(2) == 0),
        Copy(0, 3, rng.take(2) == 0, None),
        BitmapEnd,
        Modify(0, Paint(3, 0, None)),
        BitmapAtlas(color),
        BitmapTint(gain),
        BitmapDraw(0, x, y, rng.take(2) == 0),
        BitmapEnd,
        Create(2),
        consume_source(rng, size, 0, 2),
        Render,
        End(0),
        End(2),
        Canvas(0, size),
        Create(2),
        ColdBitmapAtlas(rng.next()),
    ]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    steps.extend([
        BitmapTint(rng.next() & 0xffffff),
        BitmapDraw(0, x, y, rng.take(2) == 0),
        Copy(0, 1, rng.take(2) == 0, None),
    ]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    steps.extend([
        BitmapDraw(0, y, x, rng.take(2) == 0),
        BitmapEnd,
        consume_source(rng, size, 0, 2),
        Render,
        End(0),
        End(1),
        End(2),
        End(3),
    ]);

    let left = 1 + rng.take(w - 1);
    let top = rng.take(h);
    let cell = [
        left as i64,
        top as i64,
        (left + rng.take(w - left)) as i64,
        (top + rng.take(h - top)) as i64,
    ];
    steps.extend([
        Create(0),
        Copy(0, 1, rng.take(2) == 0, Some(cell)),
        Show(1, false),
        Copy(1, 3, false, None),
        End(0),
        CellTint(1, rng.next() & 0xffffff),
    ]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    steps.extend([
        Scale(1, (1 + rng.take(w + 2), 1 + rng.take(h + 2)), rng.take(2) == 0, None),
        Canvas(0, size),
        Modify(0, Paint(3, rng.next(), None)),
        CellDraw(1, 0, rng.take(2) == 0, x, y),
        End(1),
        Create(2),
        consume_source(rng, size, 0, 2),
        Render,
        End(0),
        End(2),
        End(3),
        ColdBitmapAtlas(rng.next()),
        ColdCellCopy(
            1,
            rng.take(2) == 0,
            [[1, 0, 1, 1], [0, 1, 1, 1], [1, 1, 1, 1]][rng.take(3)],
        ),
        BitmapEnd,
        Show(1, false),
        Copy(1, 3, false, None),
        CellTint(1, rng.next() & 0xffffff),
    ]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    steps.extend([
        Scale(1, size, rng.take(2) == 0, None),
        Canvas(0, size),
        CellDraw(1, 0, rng.take(2) == 0, 0, 0),
        End(1),
        Create(2),
        consume_source(rng, size, 0, 2),
        Render,
        End(0),
        End(2),
        End(3),
    ]);
}
