use crate::matrix::Change::H;
use crate::matrix::Change::Invert;
use crate::matrix::Change::Paint;
use crate::matrix::Change::V;
use crate::matrix::Step;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::Child;
use crate::matrix::Step::Copy;
use crate::matrix::Step::Create;
use crate::matrix::Step::DropGroup;
use crate::matrix::Step::End;
use crate::matrix::Step::GroupCopy;
use crate::matrix::Step::Merge;
use crate::matrix::Step::Modify;
use crate::matrix::Step::PageClear;
use crate::matrix::Step::Render;
use crate::matrix::Step::ScreenCopy;
use crate::matrix::Step::ScreenTile;
use crate::matrix::Step::Swap;
use crate::matrix::Step::Text;
use crate::matrix::Step::Tint;
use crate::matrix::rng::Rng;
use crate::matrix::rng::consume_source;

pub(super) fn screen_text_mix(rng: &mut Rng, size: (usize, usize), steps: &mut Vec<Step>, background: u32) {
    let (w, h) = size;
    steps.extend([
        Canvas(0, size),
        Modify(0, Paint(1, background, None)),
        Render,
        Modify(0, Paint(1, !background, None)),
        ScreenTile(rng.take(w + 1) as i64 - 1, rng.take(h + 1) as i64 - 1),
        Modify(1, Paint(1, rng.next(), None)),
    ]);
    if background & 2 != 0 {
        steps.push(Copy(1, 1, false, Some([1, 0, 1, 1])));
    }
    if background & 1 == 0 {
        steps.push(Render);
    }
    steps.extend([
        ScreenCopy(rng.take(2) == 0),
        Modify(0, Paint(1, background, None)),
        End(1),
        End(0),
        Canvas(0, size),
        Modify(0, Paint(3, rng.next(), None)),
    ]);
    let ch = b'A' + rng.take(26) as u8;
    let (x, y) = (rng.take(w + 1) as i64 - 1, rng.take(h + 1) as i64 - 1);
    steps.extend([
        Text(0, ch, x, y),
        Text(0, ch.to_ascii_lowercase(), x, y),
        PageClear(0),
        Copy(0, 1, rng.take(2) == 0, None),
    ]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    steps.extend([Text(0, ch, x, y), End(1), Create(2)]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    steps.push(consume_source(rng, size, 3, 2));
    steps.push(Merge(3, 2, rng.take(2) == 0, 0, 0));
    let x = rng.take(w) as i64;
    let y = rng.take(h) as i64;
    let z = rng.take(3) as i64 - 1;
    steps.extend([
        Child(0, x, y, z, true),
        Tint(0, rng.next()),
        Child(1, x - rng.take(2) as i64, y - rng.take(2) as i64, 0, rng.take(3) != 0),
        Tint(1, rng.next()),
    ]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    let crop = [rng.take(w) as i64, rng.take(h) as i64, w as i64 - 1, h as i64 - 1];
    steps.extend([
        GroupCopy(3, rng.take(2) == 0, Some(crop)),
        Tint(0, rng.next()),
        GroupCopy(1, rng.take(2) == 0, None),
        DropGroup,
    ]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    let order = if rng.take(2) == 0 { [0, 1] } else { [1, 0] };
    for src in order {
        let dst = 2 + rng.take(2);
        steps.push(consume_source(rng, size, src, dst));
    }
    let (a, b) = (order[0], order[1]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    steps.extend([
        Merge(a, b, rng.take(2) == 0, rng.take(3) as i64 - 1, 0),
        Swap(0, 1),
        Copy(a, 2, false, None),
        End(a),
        Modify(2, [H, V, Invert][rng.take(3)]),
        Render,
        End(b),
        End(2),
        End(3),
    ]);
}
