use yu_engine::capture::GfxCapture;
use yu_format::Codec;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::LayerCapture;
use yu_gfx::Viewport;
use yu_vfs::SharedMem;

use crate::matrix::Change::H;
use crate::matrix::Change::Invert;
use crate::matrix::Change::Paint;
use crate::matrix::Change::V;
use crate::matrix::SIZES;
use crate::matrix::Step::Alpha;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::Copy;
use crate::matrix::Step::Create;
use crate::matrix::Step::End;
use crate::matrix::Step::Mask;
use crate::matrix::Step::Modify;
use crate::matrix::Step::Render;
use crate::matrix::Step::Scale;
use crate::matrix::Step::ScaleTo;
use crate::matrix::Step::Show;
use crate::matrix::cases_copy::cross_scale_cases;
use crate::matrix::cases_copy::direct_changes;
use crate::matrix::cases_copy::scale_cases;
use crate::matrix::fixtures::fixture;
use crate::matrix::merge;
use crate::matrix::runner::Runner;
use crate::matrix::step::empty_store;
use crate::matrix::step_event::event;
use crate::screen_copy_table;

#[test]
fn mismatched_mask_rejects_write_and_keeps_known_pixels() {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    let mut store = empty_store();
    let original = fixture(3, 3, 42, 0);
    store.insert_rgba(b"A", 3, 3, original.clone());
    gfx.set_resident_assets(store.resident_assets());
    let mut capture = GfxCapture::new(empty_store(), SharedMem::new(Codec::Cp932));
    for step in [
        Create(0),
        Copy(0, 1, true, None),
        Scale(1, (1, 3), false, None),
        Mask(1, 0),
    ] {
        gfx.consume_events(&[event(&table, 1, step)]);
    }
    assert!(
        gfx.diagnostics()
            .iter()
            .any(|d| d.code == "gfx.mask.unsupported" && d.detail.contains("gfx.mask.size.mismatch"))
    );
    assert!(gfx.images().is_empty());
    assert_eq!(capture.capture(&gfx, b"A").unwrap().unwrap().rgba, original);
}

fn mask_cases(runner: &mut Runner) {
    for size in SIZES {
        for (src, setup) in [
            (0, vec![Create(0)]),
            (0, vec![Canvas(0, size), Modify(0, Paint(3, 0x001afa47, None))]),
            (1, vec![Create(0), Copy(0, 1, true, None), End(0)]),
            (1, vec![Create(0), Copy(0, 1, false, Some([1, 0, 2, 2])), End(0)]),
        ] {
            let source_size = if setup.iter().any(|step| matches!(step, Copy(_, _, _, Some(_)))) {
                (2, 3)
            } else {
                size
            };
            let mut targets = vec![
                vec![Canvas(2, source_size), Modify(2, Paint(3, 0x81112233, None))],
                vec![Copy(src, 2, true, None)],
                vec![Copy(src, 2, false, None)],
            ];
            if source_size == size {
                targets.insert(0, vec![Create(2)]);
            }
            for target in targets {
                for visible in [true, false] {
                    for cross in [false, true] {
                        let mut steps = setup.clone();
                        steps.extend_from_slice(&target);
                        steps.extend([
                            Show(src, visible),
                            Show(2, !visible),
                            Alpha(src, 0),
                            Alpha(2, 129),
                            Copy(2, 3, false, None),
                        ]);
                        if cross {
                            steps.push(Render);
                        }
                        steps.extend([
                            Mask(src, 2),
                            Mask(src, 2),
                            Modify(src, Invert),
                            End(src),
                            Create(src),
                            Render,
                            Mask(2, 2),
                            Render,
                        ]);
                        if let Err((index, err)) = runner.run(size, 42, &steps) {
                            panic!("size={size:?} step={index} {err:?} trace={steps:?}");
                        }
                    }
                }
            }
        }
    }
}

pub(super) fn parameterized(runner: &mut Runner) {
    for (w, h) in SIZES {
        for left in [0, 1, w - 1] {
            let rect = Some([left as i64, 0, (left + w) as i64, h as i64]);
            let steps = [
                Create(0),
                Copy(0, 1, true, None),
                ScaleTo(0, 2, (w + 1, h + 1), false, rect),
                Modify(0, Invert),
                ScaleTo(1, 3, (w + 1, h + 1), false, rect),
                End(1),
                Render,
            ];
            runner.run((w, h), 42, &steps).unwrap();
        }
    }
    mask_cases(runner);
    merge::cases(runner);
    cross_scale_cases(runner);
    scale_cases(runner);
    direct_changes(runner, false);
    direct_changes(runner, true);
    for size in SIZES {
        let (w, h) = (size.0 as i64, size.1 as i64);
        for region in [None, Some([1, -1, w, h - 2])] {
            for visible in [false, true] {
                for cross_frame in [false, true] {
                    for shared in [false, true] {
                        let mut steps = vec![
                            Create(0),
                            Show(0, visible),
                            Copy(0, 1, true, region),
                            Copy(0, 2, false, region),
                            End(0),
                        ];
                        if shared {
                            steps.push(Copy(1, 3, false, None));
                        }
                        if cross_frame {
                            steps.push(Render);
                        }
                        steps.extend([Create(0), Show(0, false), Show(2, false)]);
                        for op in [
                            H,
                            V,
                            Invert,
                            Paint(1, 0x00991230, Some([-1, 1, 1, h])),
                            Paint(2, 77, Some([0, 0, w - 1, h - 1])),
                            Paint(3, 0x315f6800, Some([1, 0, w - 1, h - 2])),
                        ] {
                            steps.extend([Modify(1, op), Render, Modify(1, op)]);
                        }
                        steps.extend([Modify(1, H), Modify(1, V), Render, Show(1, true), Render]);
                        if shared {
                            steps.extend([Modify(3, Invert), Render]);
                        }
                        if let Err((n, err)) = runner.run(size, 42, &steps) {
                            panic!(
                                "size={size:?}, region={region:?}, visible={visible}, cross_frame={cross_frame}, shared={shared}, step={n} {:?}: {err:?}",
                                steps[n]
                            );
                        }
                    }
                }
            }
        }
    }
}
