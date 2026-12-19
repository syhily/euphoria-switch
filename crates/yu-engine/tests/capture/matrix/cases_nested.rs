use std::rc::Rc;

use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::SizeU32;
use yu_gfx::Viewport;

use crate::matrix::Change::Invert;
use crate::matrix::Change::Paint;
use crate::matrix::SIZES;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::Child;
use crate::matrix::Step::DropGroup;
use crate::matrix::Step::DropNested;
use crate::matrix::Step::End;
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
use crate::matrix::legal_steps::legal;
use crate::matrix::runner::Runner;
use crate::matrix::step::check_state;
use crate::matrix::step::send_step;
use crate::matrix::step_event::event;

pub(super) fn nested_cases(runner: &mut Runner) {
    for size in SIZES {
        for screen in [false, true] {
            for attrs in [false, true] {
                for (dx, dy, x, z, show) in [
                    (0, 0, 1, 1, true),
                    (-1, 0, 1, 0, true),
                    (1, 1, -1, -1, true),
                    (0, 0, 0, 1, false),
                ] {
                    let mut steps = if screen {
                        vec![Canvas(0, size), Modify(0, Paint(1, 0x173651, None))]
                    } else {
                        vec![Child(0, 0, 0, 0, true), Tint(0, 0x173651)]
                    };
                    steps.extend([
                        NestedImage(screen, 0x835ad2, dx, dy),
                        PlaceGroup(screen, x, 1, if screen { 1 } else { z }, show),
                        Render,
                    ]);
                    if screen {
                        steps.extend([ScreenCopy(attrs), DropNested, End(0)]);
                    } else {
                        steps.extend([
                            GroupCopy(3, attrs, Some([1, 0, 2, 2])),
                            NestedImage(false, 0x93dc26, 0, 0),
                            PlaceGroup(false, 1, 1, 1, true),
                            GroupCopy(2, attrs, None),
                            DropGroup,
                        ]);
                    }
                    steps.push(Render);
                    assert!(legal(&steps), "{steps:?}");
                    runner
                        .run(size, 42, &steps)
                        .unwrap_or_else(|err| panic!("{steps:?} {err:?}"));
                }
            }
        }
    }
}

#[test]
fn nested_group_shares_static_versions_until_input_replacement() {
    let mut runner = Runner::new(false);
    let mut gfx = GfxState::new(runner.table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    gfx.set_resident_assets(runner.soft.textures().resident_assets());
    gfx.set_asset_size(b"glyph", SizeU32 { width: 2, height: 2 });
    runner.publish_bitmap(0x835ad2);
    let original = Rc::downgrade(&runner.soft.textures_mut().resolve_shared(b"glyph").unwrap());
    let apply = |gfx: &mut GfxState, step| {
        send_step(gfx, &runner.table, 1, (3, 3), step);
        check_state(gfx).unwrap();
    };
    for step in [
        Child(0, 0, 0, 0, true),
        Tint(0, 0x173651),
        NestedImage(false, 0x835ad2, 0, 0),
        PlaceGroup(false, 1, 1, 1, true),
        GroupCopy(2, false, None),
        GroupCopy(3, true, None),
    ] {
        apply(&mut gfx, step);
    }
    let get = |gfx: &GfxState, name| {
        gfx.layer_surface(&yu_gfx::path::normalize(name, None, false).path)
            .unwrap()
    };
    let first = get(&gfx, b"C");
    let second = get(&gfx, b"D");
    assert_eq!(first.pending_depth(), 2);
    assert_eq!(first, second);
    let old = first.to_texture();
    assert_eq!(second.pending_depth(), 0);
    runner.publish_bitmap(0xed3f92);
    assert!(original.upgrade().is_none());
    gfx.consume_events(&[event(&runner.table, 1, GroupCopy(3, false, None))]);
    check_state(&gfx).unwrap();
    assert_ne!(old.rgba, get(&gfx, b"D").to_texture().rgba);
    assert_eq!(old.rgba, get(&gfx, b"C").to_texture().rgba);
}

#[test]
fn nested_group_preserves_local_clip_order_and_frozen_pixels() {
    nested_cases(&mut Runner::new(false));
}

pub(super) fn picture_cases(runner: &mut Runner, screen: bool) {
    for size in SIZES {
        for view in [
            PictureView::Resident,
            PictureView::Frozen,
            PictureView::Crop([1, 0, 1, 1]),
            PictureView::Cell([0, 1, 1, 1], 0x4080e0),
            PictureView::Cell([0, 0, 0, 1], 0xc06090),
        ] {
            for attrs in [false, true] {
                for x in [-1, 0, 1] {
                    let mut steps = if screen {
                        vec![Canvas(0, size), Modify(0, Paint(1, 0x0c2436, None))]
                    } else {
                        vec![Child(0, 0, 0, 0, true), Tint(0, 0x0c2436)]
                    };
                    steps.push(Picture {
                        screen,
                        rgb: 0xdcad30,
                        x,
                        y: 0,
                        z: if screen { 1 } else { x },
                    });
                    view.append(&mut steps, screen);
                    if !matches!(view, PictureView::Resident) {
                        steps.push(Render);
                    }
                    if screen {
                        steps.extend([ScreenCopy(attrs), End(1), End(0)]);
                    } else {
                        steps.extend([GroupCopy(3, attrs, Some([0, 0, 2, 2])), Tint(1, 0xff0000), DropGroup]);
                    }
                    steps.extend([Render, End(3), Render]);
                    assert!(legal(&steps), "{steps:?}");
                    runner
                        .run_stream(size, 42, steps.iter().copied(), |runner, frame, model, gfx| {
                            if model.layers.iter().all(Option::is_none) && model.children.iter().all(Option::is_none) {
                                assert!(frame.frozen_pixels.is_empty());
                            }
                            runner.render(frame, model, gfx)
                        })
                        .unwrap_or_else(|err| panic!("{steps:?} {err:?}"));
                }
            }
        }
    }
}

#[test]
fn picture_group_copy() {
    picture_cases(&mut Runner::new(false), false);
}

#[test]
fn picture_screen_copy() {
    picture_cases(&mut Runner::new(false), true);
}

#[test]
fn screen_copy_after_unchanged_frame_freezes_without_backbuffer() {
    unchanged_screen_cases(&mut Runner::new(false));
}

pub(super) fn unchanged_screen_cases(runner: &mut Runner) {
    for attrs in [true, false] {
        let steps = [
            Canvas(0, (3, 3)),
            Modify(0, Paint(1, 0x123456, None)),
            ScreenTile(1, 1),
            Modify(1, Paint(1, 0x654321, None)),
            Render,
            ScreenCopy(attrs),
            Modify(1, Invert),
            End(0),
            End(1),
            Render,
            End(3),
            Render,
        ];
        assert!(legal(&steps));
        runner
            .run_stream((3, 3), 0, steps, |runner, frame, model, gfx| {
                assert!(frame.screen_snapshots.is_empty());
                let live_layers = model.layers.iter().flatten().count();
                assert!(frame.frozen_pixels.len() <= live_layers);
                runner.render(frame, model, gfx)
            })
            .unwrap();
    }
}
