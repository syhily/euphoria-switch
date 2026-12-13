use super::*;

fn sequence(
    size: (usize, usize),
    screen: bool,
    crop: bool,
    scale: (i64, i64),
    attrs: bool,
    rgb: u32,
) -> Vec<Step> {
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
            steps.push(FreezePicture(true, Some([0, 0, 1, 0])));
        }
    }
    steps.push(AffinePicture(screen, scale.0, scale.1));
    if attrs {
        steps.push(Render);
    }
    if screen {
        steps.extend([ScreenCopy(attrs), End(1), End(0)]);
    } else {
        steps.extend([
            GroupCopy(3, attrs, None),
            GroupCopy(1, false, None),
            DropGroup,
            End(1),
        ]);
    }
    steps
}

pub(super) fn cases(runner: &mut Runner) {
    for screen in [false, true] {
        for crop in [false, true] {
            if crop && !screen {
                continue;
            }
            for scale in [(-1, 1), (1, -1), (-1, -1)] {
                for attrs in [false, true] {
                    let mut steps = sequence((4, 4), screen, crop, scale, attrs, 0x81dc328a);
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
        let scale = ([-1, -1, 1][rng.take(3)], [-1, -1, 1][rng.take(3)]);
        steps.extend(sequence(
            size,
            screen,
            screen && rng.take(2) == 0,
            scale,
            rng.take(2) == 0,
            rng.next(),
        ));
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
fn affine_flip_and_integer_scale_freeze_in_order() {
    cases(&mut Runner::new(false));
}
