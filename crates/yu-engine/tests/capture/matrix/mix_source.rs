use super::cases_composite::PictureView;
use super::rng::Rng;
use super::rng::consume_source;
use super::*;

pub(super) fn source_mix(rng: &mut Rng, size: (usize, usize)) -> Vec<Step> {
    let mut steps = Vec::new();
    region::generate(rng, size, &mut steps);
    let (w, h) = size;
    let background = rng.next();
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
        view.append(&mut steps, screen);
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
    blend::generate(rng, size, &mut steps);
    affine::generate(rng, size, &mut steps);
    text::generate(rng, size, &mut steps);
    transition::generate(rng, size, &mut steps);
    steps
}
