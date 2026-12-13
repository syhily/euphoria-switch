use super::*;

pub(super) fn reference(dst: &mut [u8], src: &[u8], mask: &[u8], t: i64, ta: i64) {
    let ta_f = ta as f64;
    let denom = 256.0 / (256.0 / ta_f + 128.0);
    let fade = t as f64 / denom / 256.0;
    let mask_value = (f64::from(mask[0]) + 1.0) / 256.0;
    let coverage = ((fade - 0.5 * mask_value) * ta_f).clamp(0.0, 1.0);
    let a = (f64::from(src[3]) * coverage).round() / 255.0;
    for (i, d) in dst.iter_mut().enumerate() {
        let source = if i == 3 { a * 255.0 } else { f64::from(src[i]) };
        *d = (f64::from(*d) * (1.0 - a) + source * a)
            .round()
            .clamp(0.0, 255.0) as u8;
    }
}

fn sequence(
    size: (usize, usize),
    screen: bool,
    t: i64,
    ta: i64,
    attrs: bool,
    rgb: u32,
) -> Vec<Step> {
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
        steps.extend([
            Create(2),
            consume_source(rng, size, 3, 2),
            Render,
            End(2),
            End(3),
        ]);
    }
}

#[test]
fn simple_transitions_freeze_at_command_position() {
    cases(&mut Runner::new(false));
}
