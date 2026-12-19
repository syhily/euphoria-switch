use crate::matrix::Change::H;
use crate::matrix::Change::Invert;
use crate::matrix::Change::Paint;
use crate::matrix::Change::V;
use crate::matrix::Model;
use crate::matrix::SIZES;
use crate::matrix::Step::BitmapEnd;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::ColdBitmapAtlas;
use crate::matrix::Step::ColdFullCopy;
use crate::matrix::Step::Copy;
use crate::matrix::Step::Create;
use crate::matrix::Step::End;
use crate::matrix::Step::Modify;
use crate::matrix::Step::Render;
use crate::matrix::Step::Scale;
use crate::matrix::Step::Scale4;
use crate::matrix::Step::ScaleTo;
use crate::matrix::Step::Show;
use crate::matrix::runner::Runner;

pub(super) fn cold_full_copy_cases(runner: &mut Runner) {
    for attrs in [false, true] {
        for cross_frame in [false, true] {
            let mut steps = vec![ColdBitmapAtlas(0x81dc328a), ColdFullCopy(1, attrs)];
            if cross_frame {
                steps.push(Render);
            }
            steps.extend([BitmapEnd, Render, End(1)]);
            runner
                .run((3, 3), 42, &steps)
                .unwrap_or_else(|err| panic!("{steps:?}: {err:?}"));
        }
    }
}

#[test]
fn cold_full_copy_freezes_pixels_without_history() {
    cold_full_copy_cases(&mut Runner::new(false));
}

pub(super) fn size4_direct_cases(runner: &mut Runner) {
    for size in SIZES {
        for region in [None, Some([0, 0, size.0 as i64 - 1, size.1 as i64 - 1])] {
            for cross_frame in [false, true] {
                for chain in [false, true] {
                    let mut steps = vec![Create(0), Scale4(0, (5, 4), region)];
                    if chain {
                        steps.push(Scale(0, (3, 3), true, None));
                    }
                    if cross_frame {
                        steps.push(Render);
                    }
                    if chain || region.is_some() {
                        steps.extend([Copy(0, 1, false, None), Modify(0, H)]);
                    }
                    steps.extend([Render, End(0)]);
                    if chain || region.is_some() {
                        steps.push(End(1));
                    }
                    runner
                        .run(size, 42, &steps)
                        .unwrap_or_else(|err| panic!("{steps:?}: {err:?}"));
                }
            }
        }
    }
}

#[test]
fn size4_zero_ratio_then_identity_scale_model() {
    let mut model = Model::new((3, 3), 42);
    model.execute(Create(0)).unwrap();
    let before = model.layers[0].clone().unwrap();
    model.execute(Scale4(0, (5, 4), None)).unwrap();
    assert_eq!(model.layers[0].as_ref(), Some(&before));
    model.execute(Scale(0, (3, 3), true, None)).unwrap();
    assert_eq!(model.layers[0].as_ref(), Some(&before));
}

#[test]
fn size4_scales_freeze_without_history() {
    size4_direct_cases(&mut Runner::new(false));
}

pub(super) fn direct_changes(runner: &mut Runner, solid: bool) {
    for size in SIZES {
        let (w, h) = (size.0 as i64, size.1 as i64);
        let paints = [None, Some([-1, 1, w - 2, h]), Some([w, 0, w + 1, h])]
            .into_iter()
            .flat_map(|rect| {
                [
                    Paint(1, 0x3a0945be, rect),
                    Paint(2, 0x4f, rect),
                    Paint(3, 0x517bd207, rect),
                ]
            });
        for change in [H, V, Invert].into_iter().chain(paints) {
            for visible in [false, true] {
                for cross_frame in [false, true] {
                    for shared in [false, true] {
                        let mut steps = if solid {
                            vec![Canvas(0, size), Modify(0, Paint(3, 0x823591ec, None))]
                        } else {
                            vec![Create(0)]
                        };
                        steps.push(Show(0, visible));
                        if shared {
                            steps.push(Copy(0, 1, true, None));
                        }
                        if cross_frame {
                            steps.push(Render);
                        }
                        steps.extend([
                            Modify(0, change),
                            Copy(0, 2, false, None),
                            Render,
                            Modify(0, change),
                            Render,
                            End(0),
                            Create(0),
                            Render,
                        ]);
                        if let Err((n, err)) = runner.run(size, 42, &steps) {
                            panic!("size={size:?}, step={n} {:?}: {err:?}, trace={steps:?}", steps[n]);
                        }
                    }
                }
            }
        }
    }
}

pub(super) fn scale_cases(runner: &mut Runner) {
    for size in SIZES {
        let (w, h) = size;
        for linear in [false, true] {
            let right = w as i64 - 1;
            let bottom = h as i64 - 1;
            for (dst, region) in [
                (size, None),
                ((w + 2, h + 1), None),
                ((2, 2), None),
                ((1, h), None),
                ((w, 1), None),
                (size, Some([1, 1, right, bottom])),
                ((w + 2, h + 1), Some([-1, 0, right, bottom + 1])),
                ((2, 2), Some([0, 0, right, bottom])),
                ((1, h), Some([right, 0, right, bottom])),
                ((w, 1), Some([right + 1, -2, right + 2, -1])),
            ] {
                for (i, setup) in [
                    (0, vec![Create(0)]),
                    (0, vec![Canvas(0, size), Modify(0, Paint(3, 0x82549be6, None))]),
                    (1, vec![Create(0), Copy(0, 1, true, None), End(0)]),
                    (
                        1,
                        vec![
                            Create(0),
                            Copy(0, 1, false, Some([1, 1, w as i64 - 1, h as i64 - 1])),
                            End(0),
                        ],
                    ),
                ] {
                    for visible in [true, false] {
                        for cross_frame in [true, false] {
                            let mut steps = setup.clone();
                            steps.extend([Show(i, visible), Copy(i, 2, true, None)]);
                            if cross_frame {
                                steps.push(Render);
                            }
                            steps.extend([
                                Scale(i, dst, linear, region),
                                Copy(i, 3, false, None),
                                Render,
                                Scale(i, size, !linear, None),
                                Render,
                                End(i),
                                Render,
                            ]);
                            if let Err((n, err)) = runner.run(size, 42, &steps) {
                                panic!("size={size:?}, step={n} {:?}: {err:?}, trace={steps:?}", steps[n]);
                            }
                        }
                    }
                }
            }
        }
    }
}

pub(super) fn cross_scale_cases(runner: &mut Runner) {
    for size in SIZES {
        let (w, h) = size;
        for linear in [false, true] {
            for rect in [None, Some([-1, 1, w as i64 - 1, h as i64])] {
                for (src, setup) in [
                    (0, vec![Create(0)]),
                    (0, vec![Canvas(0, size), Modify(0, Paint(3, 0x6c47a3d9, None))]),
                    (1, vec![Create(0), Copy(0, 1, true, None), End(0)]),
                    (
                        1,
                        vec![
                            Create(0),
                            Copy(0, 1, false, Some([1, 0, w as i64, h as i64 - 2])),
                            End(0),
                        ],
                    ),
                ] {
                    for prior in [
                        vec![],
                        vec![Create(2)],
                        vec![Canvas(2, size), Modify(2, Paint(3, 0x78dd42ef, None))],
                        vec![Copy(src, 2, true, None)],
                    ] {
                        for visible in [false, true] {
                            for cross_frame in [false, true] {
                                let mut steps = setup.clone();
                                steps.push(Show(src, visible));
                                steps.extend_from_slice(&prior);
                                if !prior.is_empty() {
                                    steps.extend([Show(2, !visible), Copy(2, 3, false, None)]);
                                }
                                if cross_frame {
                                    steps.push(Render);
                                }
                                steps.extend([
                                    ScaleTo(src, 2, (w + 2, 2), linear, rect),
                                    Modify(src, Invert),
                                    End(src),
                                    Create(src),
                                    Render,
                                    Scale(2, (2, h + 1), !linear, None),
                                    Render,
                                    ScaleTo(2, src, size, linear, rect),
                                    End(2),
                                    Render,
                                ]);
                                if let Err((n, err)) = runner.run(size, 42, &steps) {
                                    panic!("size={size:?}, step={n} {:?}: {err:?}, trace={steps:?}", steps[n]);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
