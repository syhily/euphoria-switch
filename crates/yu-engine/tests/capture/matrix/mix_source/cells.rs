use crate::matrix::Change::Paint;
use crate::matrix::Step;
use crate::matrix::Step::Alpha;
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
use crate::matrix::Step::Priority;
use crate::matrix::Step::Render;
use crate::matrix::Step::Show;
use crate::matrix::Step::Text;
use crate::matrix::merge;
use crate::matrix::rng::Rng;
use crate::matrix::rng::consume_source;

pub(super) fn alpha_cell_mix(rng: &mut Rng, size: (usize, usize), steps: &mut Vec<Step>, background: u32) {
    let (w, h) = size;
    let alphas = merge::GLYPH_ALPHA;
    let src = alphas[rng.take(alphas.len())];
    let dst = alphas[rng.take(alphas.len() - usize::from(src == 256))];
    let (tx, ty) = (rng.take(w - 1) as i64, rng.take(h - 1) as i64);
    let ch = b'A' + rng.take(26) as u8;
    steps.extend([
        ColdBitmapAtlas(rng.next()),
        ColdCellCopy(1, rng.take(2) == 0, [0, 0, 0, 1]),
        BitmapEnd,
        Show(1, false),
        CellTint(1, rng.next() & 0xffffff),
        Alpha(1, src),
        Canvas(0, size),
        Modify(0, Paint(3, rng.next(), None)),
        Text(0, ch, tx, ty),
        Copy(0, 3, rng.take(2) == 0, None),
        Alpha(0, dst),
        Render,
        CellDraw(1, 0, rng.take(2) == 0, tx, ty),
        Copy(0, 2, rng.take(2) == 0, None),
    ]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    if rng.take(2) == 0 {
        steps.push(Text(0, ch.to_ascii_lowercase(), tx, ty));
    } else {
        steps.push(consume_source(rng, size, 0, 2));
    }
    steps.extend([End(1), Render, End(0), End(2), End(3)]);
    if rng.take(2) == 0 {
        steps.push(Create(0));
    } else {
        steps.extend([Create(1), Copy(1, 0, rng.take(2) == 0, Some(rng.rect(size))), End(1)]);
    }
    steps.extend([
        Text(0, ch, tx, ty),
        Copy(0, 3, rng.take(2) == 0, None),
        BitmapAtlas(rng.next()),
        BitmapTint(rng.next() & 0xffffff),
        BitmapDraw(0, tx, ty, rng.take(2) == 0),
        BitmapEnd,
    ]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    steps.extend([
        Text(0, ch.to_ascii_lowercase(), tx, ty),
        Create(2),
        consume_source(rng, size, 0, 2),
        Priority(0, (background & 1) as u8),
        Render,
        End(0),
        End(2),
        End(3),
    ]);
}
