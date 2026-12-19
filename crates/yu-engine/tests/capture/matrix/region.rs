use crate::matrix::Change::Paint;
use crate::matrix::Rect;
use crate::matrix::SIZES;
use crate::matrix::Step;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::Create;
use crate::matrix::Step::End;
use crate::matrix::Step::Modify;
use crate::matrix::Step::Render;
use crate::matrix::Step::Scale;
use crate::matrix::Step::ScreenCopyRegion;
use crate::matrix::Step::ScreenTile;
use crate::matrix::rng::Rng;
use crate::matrix::rng::consume_source;
use crate::matrix::runner::Runner;

fn rect(rng: &mut Rng, size: (usize, usize)) -> Rect {
    let (w, h) = size;
    let left = rng.take(w) as i64;
    let top = rng.take(h) as i64;
    [
        left,
        top,
        left + rng.take(w - left as usize) as i64,
        top + rng.take(h - top as usize) as i64,
    ]
}

fn sequence(size: (usize, usize), region: Rect, attrs: bool, cross_frame: bool, rgb: u32) -> Vec<Step> {
    let mut steps = vec![
        Canvas(0, size),
        Modify(0, Paint(1, !rgb, None)),
        ScreenTile(-1, 1),
        Modify(1, Paint(3, rgb, None)),
    ];
    if cross_frame {
        steps.push(Render);
    }
    steps.extend([ScreenCopyRegion(attrs, region), End(1), End(0), Render]);
    steps
}

pub(super) fn cases(runner: &mut Runner) {
    for size in SIZES {
        let (w, h) = size;
        for region in [
            [0, 0, w as i64 - 1, h as i64 - 1],
            [1, 0, w as i64 - 1, 2.min(h as i64 - 1)],
            [w as i64 - 1, h as i64 - 1, w as i64 - 1, h as i64 - 1],
            [0, 1, 1.min(w as i64 - 1), h as i64 - 1],
            [0, 1, 0, h as i64 - 1],
        ] {
            for attrs in [false, true] {
                for cross_frame in [false, true] {
                    let steps = sequence(size, region, attrs, cross_frame, 0x81835ad2);
                    runner
                        .run(size, 0, &steps)
                        .unwrap_or_else(|err| panic!("{steps:?}: {err:?}"));
                }
            }
        }
    }
    let steps = sequence((7, 5), [0, 2, 0, 4], true, true, 0x26431c9a);
    runner
        .run((7, 5), 11, &steps)
        .unwrap_or_else(|err| panic!("{steps:?}: {err:?}"));
}

pub(super) fn generate(rng: &mut Rng, size: (usize, usize), steps: &mut Vec<Step>) {
    let region = rect(rng, size);
    steps.extend(sequence(size, region, rng.take(2) == 0, rng.take(2) == 0, rng.next()));
    let target = (
        (region[2] - region[0] + 1) as usize,
        (region[3] - region[1] + 1) as usize,
    );
    steps.extend([
        Create(2),
        Scale(2, target, false, None),
        consume_source(rng, size, 3, 2),
        Render,
        End(2),
        End(3),
    ]);
}

#[test]
fn screen_regions_freeze_at_command_position() {
    cases(&mut Runner::new(false));
}
