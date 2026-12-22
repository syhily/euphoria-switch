use crate::matrix::Change::Paint;
use crate::matrix::Step;
use crate::matrix::Step::Alpha;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::Child;
use crate::matrix::Step::Create;
use crate::matrix::Step::DropGroup;
use crate::matrix::Step::DropNested;
use crate::matrix::Step::End;
use crate::matrix::Step::GroupAlpha;
use crate::matrix::Step::GroupCopy;
use crate::matrix::Step::Modify;
use crate::matrix::Step::NestedImage;
use crate::matrix::Step::Picture;
use crate::matrix::Step::PlaceGroup;
use crate::matrix::Step::Render;
use crate::matrix::Step::ScreenCopy;
use crate::matrix::Step::ScreenTile;
use crate::matrix::Step::Tint;
use crate::matrix::cases_composite::PictureView;
use crate::matrix::rng::Rng;
use crate::matrix::rng::consume_source;

pub(super) fn nested_mix(rng: &mut Rng, size: (usize, usize), steps: &mut Vec<Step>) {
    let (w, h) = size;
    for screen in [false, true] {
        if screen {
            steps.extend([Canvas(0, size), Modify(0, Paint(1, rng.next(), None))]);
        } else {
            steps.extend([Child(0, 0, 0, 0, true), Tint(0, rng.next())]);
        }
        steps.push(Picture {
            screen,
            rgb: rng.next(),
            x: rng.take(w + 1) as i64 - 1,
            y: rng.take(h + 1) as i64 - 1,
            z: if screen { 1 } else { rng.take(3) as i64 - 1 },
        });
        let rect = [[0, 1, 1, 1], [1, 0, 1, 1], [1, 1, 1, 1], [0, 0, 0, 1]][rng.take(4)];
        let view = match rng.take(4) {
            0 => PictureView::Resident,
            1 => PictureView::Frozen,
            2 => PictureView::Crop(rect),
            _ => PictureView::Cell(rect, rng.next() & 0xffffff),
        };
        view.append(steps, screen);
        if rng.take(2) == 0 {
            steps.push(Render);
        }
        let attrs = rng.take(2) == 0;
        if screen {
            steps.extend([ScreenCopy(attrs), End(1), End(0)]);
        } else {
            steps.extend([GroupCopy(3, attrs, None), Tint(1, rng.next()), DropGroup]);
        }
        steps.extend([Create(2), consume_source(rng, size, 3, 2), Render, End(2), End(3)]);
    }
    for screen in [false, true] {
        if screen {
            steps.extend([Canvas(0, size), Modify(0, Paint(1, rng.next(), None))]);
        } else {
            steps.extend([Child(0, 0, 0, 0, true), Tint(0, rng.next())]);
        }
        let dx = rng.take(3) as i64 - 1;
        let dy = rng.take(3) as i64 - 1;
        let x = rng.take(w - 1) as i64;
        let y = rng.take(h - 1) as i64;
        steps.extend([
            NestedImage(screen, rng.next(), dx, dy),
            PlaceGroup(screen, x, y, 1, true),
        ]);
        if rng.take(2) == 0 {
            steps.push(Render);
        }
        let attrs = rng.take(2) == 0;
        if screen {
            steps.extend([ScreenCopy(attrs), DropNested, End(0)]);
        } else {
            steps.extend([GroupCopy(3, attrs, None), DropGroup]);
        }
        steps.extend([Create(2), consume_source(rng, size, 3, 2), Render, End(2), End(3)]);
    }
    for kind in 0..4 {
        let screen = kind != 3;
        if screen {
            steps.extend([Canvas(0, size), Modify(0, Paint(1, rng.next(), None))]);
        } else {
            steps.extend([Child(0, 0, 0, 0, true), Tint(0, rng.next())]);
        }
        let alpha = 1 + rng.take(254) as i64;
        let x = rng.take(w - 1) as i64;
        let y = rng.take(h - 1) as i64;
        match kind {
            0 => steps.extend([
                Picture {
                    screen,
                    rgb: rng.next(),
                    x,
                    y,
                    z: 1,
                },
                Alpha(1, alpha),
            ]),
            1 => steps.extend([ScreenTile(x, y), Modify(1, Paint(3, rng.next(), None)), Alpha(1, alpha)]),
            _ => steps.extend([
                NestedImage(screen, rng.next(), 0, 0),
                PlaceGroup(screen, x, y, 1, true),
                GroupAlpha(screen, alpha),
            ]),
        }
        if rng.take(2) == 0 {
            steps.push(Render);
        }
        let attrs = rng.take(2) == 0;
        if screen {
            steps.extend([ScreenCopy(attrs), if kind == 2 { DropNested } else { End(1) }, End(0)]);
        } else {
            steps.extend([GroupCopy(3, attrs, None), DropGroup]);
        }
        steps.extend([Create(2), consume_source(rng, size, 3, 2), Render, End(2), End(3)]);
    }
}
