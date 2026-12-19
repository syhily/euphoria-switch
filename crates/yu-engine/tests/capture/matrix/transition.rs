use crate::matrix::Change;
use crate::matrix::Change::H;
use crate::matrix::Change::Invert;
use crate::matrix::Change::Paint;
use crate::matrix::Change::V;
use crate::matrix::Step;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::Child;
use crate::matrix::Step::Create;
use crate::matrix::Step::DropGroup;
use crate::matrix::Step::DropNested;
use crate::matrix::Step::End;
use crate::matrix::Step::GroupCopy;
use crate::matrix::Step::GroupTransition;
use crate::matrix::Step::Modify;
use crate::matrix::Step::NestedImage;
use crate::matrix::Step::Picture;
use crate::matrix::Step::PlaceGroup;
use crate::matrix::Step::Render;
use crate::matrix::Step::ScreenCopy;
use crate::matrix::Step::Tint;
use crate::matrix::Step::Transition;
use crate::matrix::Step::TransitionMask;
use crate::matrix::rng::Rng;
use crate::matrix::rng::consume_source;
use crate::matrix::runner::Runner;

pub(super) fn reference(dst: &mut [u8], src: &[u8], mask: &[u8], t: i64, ta: i64, layer_alpha: i64, pixel_alpha: bool) {
    if let Some(out) = yu_gfx::mask_transition_normal(
        [dst[0], dst[1], dst[2], dst[3]],
        [src[0], src[1], src[2], src[3]],
        [mask[0], mask[1], mask[2], mask[3]],
        t as i16,
        ta as i16,
        layer_alpha as i16,
        pixel_alpha,
    ) {
        dst.copy_from_slice(&out);
        return;
    }
    let per_channel = layer_alpha >= 256 && ta > 0 && ta < 256;
    let weight = |m: i32| -> f64 {
        let t = t.clamp(0, 256) as i32;
        let raw = if t <= 0 {
            0
        } else if t >= 256 {
            256
        } else {
            let ta = ta.clamp(0, 256) as i32;
            if ta >= 256 {
                if m < 256 - t { 0 } else { 256 }
            } else {
                let v = ((m * ta) >> 1) + (ta >> 1) * t - 128 * ta + t;
                (v.min(255) + 1).max(0)
            }
        };
        if raw <= 1 {
            0.0
        } else {
            (f64::from(raw.min(256)) / 256.0 * 255.0).round() / 255.0
        }
    };
    for i in 0..3 {
        let m = if per_channel { i } else { 2 };
        let eff = weight(i32::from(mask[m]));
        let a = (f64::from(src[3]) * eff).round() / 255.0;
        let d = &mut dst[i];
        *d = (f64::from(*d) * (1.0 - a) + f64::from(src[i]) * a)
            .round()
            .clamp(0.0, 255.0) as u8;
    }
}

fn sequence(size: (usize, usize), screen: bool, t: i64, ta: i64, attrs: bool, rgb: u32) -> Vec<Step> {
    let mut steps = if screen {
        vec![
            Canvas(0, size),
            Modify(0, Paint(1, !rgb, None)),
            Picture {
                screen: true,
                rgb,
                x: 0,
                y: 0,
                z: 1,
            },
        ]
    } else {
        vec![
            Child(0, 0, 0, 0, true),
            Tint(0, !rgb),
            Child(1, 0, 0, 1, true),
            Tint(1, rgb),
        ]
    };
    steps.extend([TransitionMask(0x80c832), Transition(screen, t, ta)]);
    if attrs {
        steps.push(Render);
    }
    if screen {
        steps.extend([ScreenCopy(attrs), End(1), End(2), End(0)]);
    } else {
        steps.extend([GroupCopy(3, attrs, None), DropGroup, End(2)]);
    }
    steps
}

fn group_sequence(
    size: (usize, usize),
    screen: bool,
    t: i64,
    attrs: bool,
    rgb: u32,
    change: Option<Change>,
) -> Vec<Step> {
    let mut steps = if screen {
        vec![Canvas(0, size), Modify(0, Paint(1, !rgb, None))]
    } else {
        vec![Child(0, 0, 0, 0, true), Tint(0, !rgb)]
    };
    steps.extend([
        NestedImage(screen, rgb, 0, 0),
        PlaceGroup(screen, 0, 0, 1, true),
        TransitionMask(0x80c832),
    ]);
    if let Some(change) = change {
        steps.push(Modify(2, change));
    }
    steps.push(GroupTransition(screen, t, 2));
    if attrs {
        steps.push(Render);
    }
    if screen {
        steps.extend([ScreenCopy(attrs), DropNested, End(2), End(0)]);
    } else {
        steps.extend([GroupCopy(3, attrs, None), DropGroup, End(2)]);
    }
    steps
}

pub(super) fn cases(runner: &mut Runner) {
    for screen in [false, true] {
        for ta in [2, 64] {
            for t in [0, 128, 256] {
                for attrs in [false, true] {
                    let mut steps = sequence((4, 4), screen, t, ta, attrs, 0x81dc328a);
                    steps.push(Render);
                    runner
                        .run((4, 4), 0, &steps)
                        .unwrap_or_else(|err| panic!("{steps:?}: {err:?}"));
                }
            }
        }
    }
    for screen in [false, true] {
        for t in [0, 128, 256] {
            for change in [None, Some(H), Some(V), Some(Invert)] {
                for attrs in [false, true] {
                    let mut steps = group_sequence((4, 4), screen, t, attrs, 0x81dc328a, change);
                    steps.push(Render);
                    runner
                        .run((4, 4), 0, &steps)
                        .unwrap_or_else(|err| panic!("{steps:?}: {err:?}"));
                }
            }
        }
    }
}

pub(super) fn generate(rng: &mut Rng, size: (usize, usize), steps: &mut Vec<Step>) {
    for screen in [false, true] {
        let t = [0, 128, 256][rng.take(3)];
        let attrs = rng.take(2) == 0;
        let rgb = rng.next();
        if rng.take(2) == 0 {
            steps.extend(sequence(
                size,
                screen,
                t,
                if rng.take(2) == 0 { 2 } else { 64 },
                attrs,
                rgb,
            ));
        } else {
            let change = [None, Some(H), Some(V), Some(Invert)][rng.take(4)];
            steps.extend(group_sequence(size, screen, t, attrs, rgb, change));
        }
        steps.extend([Create(2), consume_source(rng, size, 3, 2), Render, End(2), End(3)]);
    }
}

#[test]
fn simple_transitions_freeze_at_command_position() {
    cases(&mut Runner::new(false));
}
