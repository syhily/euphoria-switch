use crate::matrix::Change::Paint;
use crate::matrix::Step;
use crate::matrix::Step::AffinePicture;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::Child;
use crate::matrix::Step::Create;
use crate::matrix::Step::DropGroup;
use crate::matrix::Step::End;
use crate::matrix::Step::FreezePicture;
use crate::matrix::Step::GroupCopy;
use crate::matrix::Step::Modify;
use crate::matrix::Step::NestedImage;
use crate::matrix::Step::Picture;
use crate::matrix::Step::PlaceGroup;
use crate::matrix::Step::Render;
use crate::matrix::Step::ScreenCopy;
use crate::matrix::Step::Tint;
use crate::matrix::rng::Rng;
use crate::matrix::rng::consume_source;
use crate::matrix::runner::Runner;

pub(super) fn contains_sized(x: i64, y: i64, dx: i64, dy: i64, source: (usize, usize), scale: (i64, i64)) -> bool {
    let sx = if scale.0 < 0 { x - dx - 1 } else { dx - x };
    let sy = if scale.1 < 0 { y - dy - 1 } else { dy - y };
    (0..source.0 as i64 * scale.0.abs()).contains(&sx) && (0..source.1 as i64 * scale.1.abs()).contains(&sy)
}

pub(super) struct SamplePos {
    pub x: i64,
    pub y: i64,
    pub dx: i64,
    pub dy: i64,
}

pub(super) fn sample_sized(
    source: &[[u8; 4]],
    source_size: (usize, usize),
    pos: SamplePos,
    scale: (i64, i64),
    linear: bool,
) -> [u8; 4] {
    let SamplePos { x, y, dx, dy } = pos;
    let dw = source_size.0 as i64 * scale.0.abs();
    let dh = source_size.1 as i64 * scale.1.abs();
    let sx = if scale.0 < 0 { x - dx - 1 } else { dx - x };
    let sy = if scale.1 < 0 { y - dy - 1 } else { dy - y };
    if source_size.0 == 0 || source_size.1 == 0 || !(0..dw).contains(&sx) || !(0..dh).contains(&sy) {
        return [0; 4];
    }
    if !linear {
        return source
            [(sy * source_size.1 as i64 / dh * source_size.0 as i64 + sx * source_size.0 as i64 / dw) as usize];
    }
    let axis = |d: i64, extent: i64, source_len: usize| {
        let position = ((d as f64 + 0.5) / extent as f64 - 0.5).clamp(0.0, 1.0);
        let base = position.floor();
        ((base as usize).min(source_len - 1), position - base)
    };
    let (x0, fx) = axis(sx, scale.0.abs(), source_size.0);
    let (y0, fy) = axis(sy, scale.1.abs(), source_size.1);
    let x1 = (x0 + 1).min(source_size.0 - 1);
    let y1 = (y0 + 1).min(source_size.1 - 1);
    let weights = [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy];
    let taps = [
        source[y0 * source_size.0 + x0],
        source[y0 * source_size.0 + x1],
        source[y1 * source_size.0 + x0],
        source[y1 * source_size.0 + x1],
    ];
    std::array::from_fn(|c| {
        let value = taps
            .iter()
            .zip(weights)
            .map(|(px, w)| f64::from(px[c]) * w)
            .sum::<f64>();
        value.round().clamp(0.0, 255.0) as u8
    })
}

pub(super) fn sample(source: &[[u8; 4]], x: i64, y: i64, dx: i64, dy: i64, scale: (i64, i64), linear: bool) -> [u8; 4] {
    sample_sized(source, (2, 2), SamplePos { x, y, dx, dy }, scale, linear)
}

fn sequence(size: (usize, usize), screen: bool, crop: bool, scale: (i64, i64), attrs: bool, rgb: u32) -> Vec<Step> {
    let mut steps = if screen {
        vec![Canvas(0, size), Modify(0, Paint(1, !rgb, None))]
    } else {
        vec![
            Child(0, 0, 0, 0, true),
            Tint(0, !rgb),
            NestedImage(false, rgb, 0, 0),
            PlaceGroup(false, 1, 1, 1, true),
        ]
    };
    if screen {
        steps.push(Picture {
            screen: true,
            rgb,
            x: 1,
            y: 1,
            z: 1,
        });
        if crop {
            let rect = if scale.0.abs() > 1 || scale.1.abs() > 1 {
                [0, 0, 1, 1]
            } else {
                [0, 0, 1, 0]
            };
            steps.push(FreezePicture(true, Some(rect)));
        }
    }
    steps.push(AffinePicture(screen, scale.0, scale.1));
    if attrs {
        steps.push(Render);
    }
    if screen {
        steps.extend([ScreenCopy(attrs), End(1), End(0)]);
    } else {
        steps.extend([GroupCopy(3, attrs, None), GroupCopy(1, false, None), DropGroup, End(1)]);
    }
    steps
}

pub(super) fn cases(runner: &mut Runner) {
    for screen in [false, true] {
        for crop in [false, true] {
            if crop && !screen {
                continue;
            }
            for scale in [(-1, 1), (1, -1), (-1, -1), (2, 1), (1, 3), (-2, 3), (3, -2)] {
                for attrs in [false, true] {
                    for linear in [false, true] {
                        runner.linear = linear;
                        let mut steps = sequence((7, 5), screen, crop, scale, attrs, 0x81dc328a);
                        steps.push(Render);
                        runner
                            .run((7, 5), 0, &steps)
                            .unwrap_or_else(|err| panic!("{linear} {steps:?}: {err:?}"));
                    }
                }
            }
        }
    }
    runner.linear = false;
}

pub(super) fn generate(rng: &mut Rng, size: (usize, usize), steps: &mut Vec<Step>) {
    for screen in [false, true] {
        let scale = ([-2, -1, 1, 2][rng.take(4)], [-2, -1, 1, 3][rng.take(4)]);
        steps.extend(sequence(
            size,
            screen,
            screen && rng.take(2) == 0,
            scale,
            rng.take(2) == 0,
            rng.next(),
        ));
        steps.extend([Create(2), consume_source(rng, size, 3, 2), Render, End(2), End(3)]);
    }
}

#[test]
fn affine_flip_and_integer_scale_freeze_in_order() {
    cases(&mut Runner::new(false));
}
