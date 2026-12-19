use crate::matrix::Change::Paint;
use crate::matrix::Step;
use crate::matrix::Step::BitmapAtlas;
use crate::matrix::Step::BitmapDraw;
use crate::matrix::Step::BitmapEnd;
use crate::matrix::Step::BitmapTint;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::Child;
use crate::matrix::Step::Copy;
use crate::matrix::Step::Create;
use crate::matrix::Step::DropGroup;
use crate::matrix::Step::End;
use crate::matrix::Step::GroupBitmap;
use crate::matrix::Step::GroupCopy;
use crate::matrix::Step::GroupText;
use crate::matrix::Step::Modify;
use crate::matrix::Step::Render;
use crate::matrix::Step::ScreenCopy;
use crate::matrix::Step::ScreenTile;
use crate::matrix::Step::Show;
use crate::matrix::Step::Text;
use crate::matrix::Step::Tint;
use crate::matrix::rng::Rng;
use crate::matrix::rng::consume_source;
use crate::matrix::runner::Runner;

fn setup(size: (usize, usize), screen: bool, bitmap: bool, rgb: u32, steps: &mut Vec<Step>) {
    if screen {
        steps.extend([Canvas(0, size), Modify(0, Paint(1, !rgb, None)), ScreenTile(1, 1)]);
    } else {
        steps.extend([
            Child(0, 0, 0, 0, true),
            Tint(0, !rgb),
            Child(1, 1, 1, 1, true),
            Tint(1, rgb),
        ]);
    }
    if bitmap {
        steps.extend([BitmapAtlas(rgb), BitmapTint(0x80c0a0)]);
        steps.push(if screen {
            BitmapDraw(1, 0, 0, false)
        } else {
            GroupBitmap
        });
    } else {
        steps.push(if screen { Text(1, b'A', 0, 0) } else { GroupText(b'A') });
    }
}

pub(super) fn cases(runner: &mut Runner) {
    for screen in [false, true] {
        for bitmap in [false, true] {
            for attrs in [false, true] {
                let mut steps = Vec::new();
                setup((4, 4), screen, bitmap, 0x81dc328a, &mut steps);
                if attrs {
                    steps.push(Render);
                }
                if screen {
                    steps.extend([ScreenCopy(attrs), Copy(3, 2, false, None), Show(2, false), End(3)]);
                } else {
                    steps.extend([GroupCopy(3, attrs, None), GroupCopy(1, false, None)]);
                }
                if bitmap {
                    steps.extend([BitmapAtlas(0x42a68c), BitmapTint(0xc080e0)]);
                    steps.push(if screen {
                        BitmapDraw(1, 0, 0, false)
                    } else {
                        GroupBitmap
                    });
                } else {
                    steps.push(if screen { Text(1, b'B', 0, 0) } else { GroupText(b'B') });
                }
                if screen {
                    steps.extend([ScreenCopy(attrs), End(1), End(0)]);
                } else {
                    steps.extend([GroupCopy(2, attrs, None), DropGroup, End(1), End(2)]);
                }
                if bitmap {
                    steps.push(BitmapEnd);
                }
                steps.push(Render);
                runner
                    .run((4, 4), 0, &steps)
                    .unwrap_or_else(|err| panic!("{steps:?}: {err:?}"));
            }
        }
    }
}

pub(super) fn generate(rng: &mut Rng, size: (usize, usize), steps: &mut Vec<Step>) {
    for screen in [false, true] {
        let bitmap = rng.take(2) == 0;
        setup(size, screen, bitmap, rng.next(), steps);
        if rng.take(2) == 0 {
            steps.push(Render);
        }
        if screen {
            steps.extend([ScreenCopy(rng.take(2) == 0), End(1), End(0)]);
        } else {
            steps.extend([GroupCopy(3, rng.take(2) == 0, None), DropGroup]);
        }
        if bitmap {
            steps.push(BitmapEnd);
        }
        steps.extend([Create(2), consume_source(rng, size, 3, 2), Render, End(2), End(3)]);
    }
}

#[test]
fn plain_text_rewrites_on_copy_source() {
    let mut runner = Runner::new(false);
    runner
        .run(
            (4, 4),
            0,
            &[
                Canvas(0, (4, 4)),
                Modify(0, Paint(1, 0x123456, None)),
                ScreenTile(1, 1),
                Text(1, b'A', 0, 0),
                Text(1, b'B', 0, 0),
            ],
        )
        .unwrap();
}

#[test]
fn text_surfaces_freeze_in_group_and_screen_order() {
    cases(&mut Runner::new(false));
}
