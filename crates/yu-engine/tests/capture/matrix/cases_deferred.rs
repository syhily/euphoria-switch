use std::rc::Rc;

use yu_engine::capture::GfxCapture;
use yu_format::Codec;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::LayerCapture;
use yu_gfx::SizeU32;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_vfs::SharedMem;

use crate::matrix::Change::Paint;
use crate::matrix::Model;
use crate::matrix::SIZES;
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
use crate::matrix::Step::GroupCopy;
use crate::matrix::Step::Modify;
use crate::matrix::Step::Picture;
use crate::matrix::Step::Render;
use crate::matrix::Step::ScreenCopy;
use crate::matrix::Step::ScreenTile;
use crate::matrix::Step::Show;
use crate::matrix::Step::Text;
use crate::matrix::Step::Tint;
use crate::matrix::runner::Runner;
use crate::matrix::step::check_report;
use crate::matrix::step::check_state;
use crate::matrix::step::empty_store;
use crate::matrix::step::send_step_model;
use crate::matrix::step_event::event;

pub(super) fn interleaved_draws(runner: &mut Runner) {
    for size in SIZES {
        for base in [
            vec![Create(0)],
            vec![Canvas(0, size)],
            vec![Create(1), Copy(1, 0, false, Some([1, 1, 2, 2])), End(1)],
        ] {
            for bitmap_first in [true, false] {
                let mut steps = base.clone();
                steps.extend([BitmapAtlas(0x4080ff), BitmapTint(0x80ff40)]);
                let text = Text(0, b'A', 0, 0);
                let glyph = BitmapDraw(0, 1, 0, false);
                let [first, second] = if bitmap_first { [glyph, text] } else { [text, glyph] };
                steps.extend([
                    first,
                    Copy(0, 2, true, None),
                    Render,
                    second,
                    Copy(0, 3, false, None),
                    BitmapEnd,
                    Text(0, b'B', -1, 1),
                    Render,
                    End(0),
                    Render,
                ]);
                runner
                    .run(size, 42, &steps)
                    .unwrap_or_else(|e| panic!("{steps:?}: {e:?}"));
            }
        }
    }
}

#[test]
fn shared_glyph_surface() {
    interleaved_draws(&mut Runner::new(false));
}

#[test]
fn plain_text_rewrites_restore_prior_glyph_in_draw_order() {
    let mut runner = Runner::new(false);
    for cross_frame in [false, true] {
        let mut steps = vec![
            Canvas(0, (3, 3)),
            Modify(0, Paint(3, 0xff000000, None)),
            Text(0, b'A', 0, 0),
            Text(0, b'B', 0, 0),
        ];
        if cross_frame {
            steps.push(Render);
        }
        steps.push(Text(0, b'A', 0, 0));
        runner.run((3, 3), 0, &steps).unwrap();
    }
}

fn deferred_composite_cases(runner: &mut Runner) {
    for screen in [false, true] {
        for read in [false, true] {
            runner.reset_renderers();
            if let Some(gpu) = &mut runner.gpu {
                gpu.set_defer_snapshots(true);
            }
            let mut gfx = GfxState::new(runner.table.clone(), GfxConfig::new(Viewport::new(3, 3)));
            gfx.set_resident_assets(runner.soft.textures().resident_assets());
            gfx.set_asset_size(b"glyph", SizeU32 { width: 2, height: 2 });
            runner.publish_bitmap(0xdcad30);
            let source = Rc::downgrade(&runner.soft.textures_mut().resolve_shared(b"glyph").unwrap());
            let mut model = Model::new((3, 3), 0);
            let mut steps = if screen {
                vec![Canvas(0, (3, 3)), Modify(0, Paint(1, 0x0c2436, None))]
            } else {
                vec![Child(0, 0, 0, 0, true), Tint(0, 0x0c2436)]
            };
            steps.push(Picture {
                screen,
                rgb: 0xdcad30,
                x: 1,
                y: 1,
                z: 1,
            });
            if screen {
                steps.extend([ScreenCopy(false), End(0), End(1)]);
            } else {
                steps.extend([GroupCopy(3, false, None), DropGroup]);
            }
            steps.extend([Show(3, false), Render, Copy(3, 2, true, None), End(3), Render]);
            for step in steps {
                model.execute(step).unwrap();
                send_step_model(&mut gfx, &runner.table, 1, (3, 3), &mut model, step);
                check_state(&gfx).unwrap();
            }
            runner.publish_bitmap(0x123456);
            assert!(source.upgrade().is_some(), "unread COPY must pin its original input");
            let frame = gfx.frame();
            let id = *frame.frozen_pixels.keys().next().unwrap();
            assert_eq!(frame.frozen_pixels.len(), 1);
            let frozen = &frame.frozen_pixels[&id];
            assert_eq!(frozen.size(), SizeU32 { width: 3, height: 3 });
            assert_eq!(*frozen, frozen.clone());
            assert_eq!(frozen.pending_depth(), 1);
            check_report(&runner.soft.render_frame(&frame).report).unwrap();
            if let Some(gpu) = &mut runner.gpu {
                gpu.render_frame_streaming(&frame).unwrap();
                assert!(!gpu.has_snapshot(id));
            }
            assert!(source.upgrade().is_some(), "hidden frame forced composition");
            if read {
                let mut capture = GfxCapture::new(empty_store(), SharedMem::new(Codec::Cp932));
                let expected = model.layers[2].as_ref().unwrap();
                assert_eq!(&capture.capture(&gfx, b"C").unwrap().unwrap().rgba, expected);
                assert_eq!(frozen.pending_depth(), 0);
                assert!(source.upgrade().is_none(), "completed composition retained its input");
                assert_eq!(&runner.soft.snapshot_surface(id).unwrap().rgba, expected);
                for ev in [
                    VmEvent::FrameStart { frame: 2 },
                    event(&runner.table, 2, Show(2, true)),
                    VmEvent::FrameEnd { frame: 2 },
                ] {
                    gfx.on_event(&ev);
                }
                runner.render(&gfx.frame(), &model, &gfx).unwrap();
            }
            drop(frame);
            for ev in [
                VmEvent::FrameStart { frame: 3 },
                event(&runner.table, 3, End(2)),
                VmEvent::FrameEnd { frame: 3 },
            ] {
                gfx.on_event(&ev);
            }
            let last = gfx.frame();
            assert!(last.frozen_pixels.is_empty());
            runner.soft.render_frame(&last);
            assert!(source.upgrade().is_none(), "disposed version retained its input");
        }
    }
}

#[test]
fn screen_contract_hashes_once_per_input_revision() {
    let runner = Runner::new(false);
    let mut gfx = GfxState::new(runner.table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    gfx.on_event(&(event(&runner.table, 1, Canvas(0, (3, 3)))));
    let builds = gfx.screen_contract_key_builds();
    let first = gfx.frame();
    let second = gfx.frame();
    assert_eq!(first.passes, second.passes);
    assert_eq!(gfx.screen_contract_key_builds(), builds + 1);
    assert!(gfx.screen_contract_key_cache_hits() >= 1);
    for _ in 0..8 {
        gfx.frame();
    }
    assert_eq!(gfx.screen_contract_key_builds(), builds + 1);
    gfx.on_event(&(VmEvent::FrameStart { frame: 2 }));
    gfx.frame();
    assert_eq!(gfx.screen_contract_key_builds(), builds + 2);
}

#[test]
fn deferred_composite_bounds_unread_screen_feedback() {
    let mut runner = Runner::new(false);
    let mut gfx = GfxState::new(runner.table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    let mut model = Model::new((3, 3), 0);
    for step in [
        Canvas(0, (3, 3)),
        Modify(0, Paint(1, 0x0c2436, None)),
        ScreenTile(1, 1),
        Modify(1, Paint(1, 0xdcad30, None)),
        ScreenCopy(false),
        End(1),
        End(0),
    ] {
        model.execute(step).unwrap();
        gfx.on_event(&(event(&runner.table, 1, step)));
    }
    let path = yu_gfx::path::normalize(b"D", None, false).path;
    let mut checkpoints = 0;
    for _ in 0..40 {
        gfx.on_event(&(event(&runner.table, 1, ScreenCopy(false))));
        check_state(&gfx).unwrap();
        let depth = gfx.layer_surface(&path).unwrap().pending_depth();
        assert!(depth <= 16);
        checkpoints += usize::from(depth == 0);
    }
    assert_eq!(checkpoints, 2);
    gfx.on_event(&(VmEvent::FrameEnd { frame: 1 }));
    let frame = gfx.frame();
    assert_eq!(frame.frozen_pixels.len(), 1);
    runner.render(&frame, &model, &gfx).unwrap();
}

#[test]
fn deferred_composite_owns_inputs_until_read_or_release() {
    deferred_composite_cases(&mut Runner::new(false));
}

#[test]
fn deferred_composite_gpu() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    deferred_composite_cases(&mut Runner::new(true));
}
