use std::cell::RefCell;
use std::rc::Rc;

use yu_engine::capture::GfxCapture;
use yu_engine::capture::SharedCapture;
use yu_format::Codec;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::LayerCapture;
use yu_gfx::SizeU32;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_render::soft::Surface;
use yu_render::soft::TextureStore;
use yu_vfs::MemSource;
use yu_vfs::SharedMem;

use crate::glyph_helpers::INK;
use crate::glyph_helpers::OTHER;
use crate::glyph_helpers::PAPER;
use crate::glyph_helpers::cold_sheet_source;
use crate::matrix::Change::Paint;
use crate::matrix::Model;
use crate::matrix::SIZES;
use crate::matrix::Step;
use crate::matrix::Step::BitmapAtlas;
use crate::matrix::Step::BitmapDraw;
use crate::matrix::Step::BitmapTint;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::CellDraw;
use crate::matrix::Step::CellTint;
use crate::matrix::Step::ColdBitmapAtlas;
use crate::matrix::Step::Copy;
use crate::matrix::Step::Create;
use crate::matrix::Step::End;
use crate::matrix::Step::Modify;
use crate::matrix::Step::PageClear;
use crate::matrix::Step::Render;
use crate::matrix::Step::Scale;
use crate::matrix::Step::Show;
use crate::matrix::Step::Text;
use crate::matrix::campaign;
use crate::matrix::runner::Runner;
use crate::matrix::step::check_state;
use crate::matrix::step::empty_store;
use crate::matrix::step_event::event;
use crate::screen_copy_table;

pub(super) fn cropped_glyph_cases(runner: &mut Runner) {
    for size in SIZES {
        for attrs in [true, false] {
            for linear in [false, true] {
                for second in [false, true] {
                    let steps = [
                        Create(0),
                        Copy(0, 1, attrs, Some([1, 1, 2, 2])),
                        Show(1, false),
                        Copy(1, 3, false, None),
                        End(0),
                        Render,
                        CellTint(1, 0xff407f),
                        Canvas(0, size),
                        Modify(0, Paint(3, 0x892248a1, None)),
                        CellDraw(1, 0, second, 1, 0),
                        Copy(0, 2, true, None),
                        Scale(1, (5, 4), linear, None),
                        Render,
                        CellDraw(1, 0, second, -1, 1),
                        End(1),
                        Render,
                    ];
                    runner
                        .run(size, 7, &steps)
                        .unwrap_or_else(|e| panic!("{size:?} {steps:?}: {e:?}"));
                }
            }
        }
    }
}

pub(super) fn cold_sheet_cases(runner: &mut Runner) {
    for attrs in [true, false] {
        runner.reset_renderers();
        let mut gfx = GfxState::new(runner.table.clone(), GfxConfig::new(Viewport::new(3, 3)));
        let mut sheet = Surface::new(513, 3, OTHER);
        sheet.rgba[511 * 4..513 * 4].copy_from_slice(&[INK, PAPER].concat());
        let bridge = cold_sheet_source(b"A.png", sheet);
        bridge.connect_glyph_loader(&mut gfx);
        gfx.set_asset_size(b"A", SizeU32 { width: 513, height: 3 });
        let apply = |gfx: &mut GfxState, step| {
            gfx.on_event(&(event(&runner.table, 1, step)));
            check_state(gfx).unwrap_or_else(|err| panic!("{step:?}: {err:?}"));
        };
        apply(&mut gfx, Create(0));
        apply(&mut gfx, Show(0, false));
        apply(&mut gfx, Copy(0, 1, attrs, Some([511, 0, 512, 0])));
        assert_eq!(bridge.0.borrow().soft.textures().decoded_count(), 1);
        apply(&mut gfx, Show(1, false));
        apply(&mut gfx, End(0));
        bridge
            .0
            .borrow_mut()
            .soft
            .textures_mut()
            .insert_rgba(b"A", 513, 3, OTHER.repeat(513 * 3));
        apply(&mut gfx, CellTint(1, 0x4080ff));
        let id = yu_gfx::path::normalize(b"B", None, false).path;
        let Some(yu_gfx::FrozenSurface::Asset(cell)) = gfx.layer_surface(&id) else {
            panic!("expected frozen cell");
        };
        assert_eq!(cell.pixels().rgba.len(), 2 * 4);
        assert_eq!(cell.canvas(), SizeU32 { width: 2, height: 1 });
        drop(cell);
        let expected = [110, 180, 253, 255, 6, 36, 253, 255].to_vec();
        let mut capture = GfxCapture::new(empty_store(), SharedMem::new(Codec::Cp932));
        assert_eq!(capture.capture(&gfx, b"B").unwrap().unwrap().rgba, expected);
        apply(&mut gfx, Canvas(2, (3, 3)));
        apply(&mut gfx, CellDraw(1, 2, attrs, 1, 0));
        apply(&mut gfx, Render);
        let mut model = Model::new((3, 3), 0);
        model.layers[1] = Some(expected);
        model.sizes[1] = (2, 1);
        let mut output = [0, 0, 0, 255].repeat(9);
        output[..4].copy_from_slice(&[128, 128, 128, 0]);
        output[4..12].copy_from_slice(&[110, 180, 253, 255, 6, 36, 253, 255]);
        model.layers[2] = Some(output);
        runner.render(&gfx.frame(), &model, &gfx).unwrap();
        for ev in [
            VmEvent::FrameStart { frame: 2 },
            event(&runner.table, 2, End(1)),
            event(&runner.table, 2, End(2)),
            VmEvent::FrameEnd { frame: 2 },
        ] {
            gfx.on_event(&ev);
        }
        assert!(gfx.frame().frozen_pixels.is_empty());
    }
}

fn invalid_sheet(gfx: &mut GfxState) -> SharedCapture {
    let mut source = MemSource::new(Codec::Cp932);
    source.insert(b"A.png", b"invalid png".to_vec()).unwrap();
    let store = TextureStore::new(Box::new(source), Codec::Cp932, vec![yu_gfx::ImageFormat::Png]);
    let bridge = SharedCapture(Rc::new(RefCell::new(GfxCapture::new(
        store,
        SharedMem::new(Codec::Cp932),
    ))));
    bridge.connect_glyph_loader(gfx);
    bridge
}

#[test]
fn failed_meido_does_not_replay_on_rebound_pixels() {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    let bridge = invalid_sheet(&mut gfx);
    let send = |gfx: &mut GfxState, steps: &[Step]| {
        for &step in steps {
            gfx.on_event(&(event(&table, 1, step)));
        }
    };
    send(
        &mut gfx,
        &[
            Canvas(0, (3, 3)),
            Modify(0, Paint(3, 0xff0c2436, None)),
            Copy(0, 1, false, None),
            End(0),
            Create(0),
            Show(0, false),
            CellTint(0, 0x000000),
        ],
    );
    assert!(gfx.images().is_empty() && gfx.copies().is_empty());
    assert!(
        gfx.diagnostics()
            .iter()
            .any(|d| d.code == yu_gfx::error::code::TEXTURE_MISSING)
    );
    bridge
        .0
        .borrow_mut()
        .soft
        .textures_mut()
        .insert_rgba(b"A", 1, 1, INK.to_vec());
    send(
        &mut gfx,
        &[
            End(0),
            Create(0),
            Show(0, false),
            CellTint(0, 0x4080ff),
            Copy(0, 2, false, None),
            End(0),
            Render,
        ],
    );
    let mut capture = GfxCapture::new(empty_store(), SharedMem::new(Codec::Cp932));
    assert_eq!(capture.capture(&gfx, b"B").unwrap().unwrap().rgba, PAPER.repeat(9));
    assert_eq!(capture.capture(&gfx, b"C").unwrap().unwrap().rgba, [110, 180, 253, 255]);
    assert!(gfx.images().is_empty() && gfx.copies().is_empty());
}

#[test]
fn cold_sheet_failure_preserves_target_until_rebind() {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    let bridge = invalid_sheet(&mut gfx);
    let copy = Copy(0, 1, true, Some([1, 0, 1, 0]));
    for step in [
        Create(0),
        Show(0, false),
        Canvas(1, (3, 3)),
        Modify(1, Paint(3, 0xff0c2436, None)),
        copy,
    ] {
        gfx.on_event(&(event(&table, 1, step)));
    }
    assert!(gfx.copies().is_empty());
    assert!(
        gfx.diagnostics()
            .iter()
            .any(|d| d.code == yu_gfx::error::code::COPY_SOURCE_GONE)
    );
    let mut capture = GfxCapture::new(empty_store(), SharedMem::new(Codec::Cp932));
    assert_eq!(capture.capture(&gfx, b"B").unwrap().unwrap().rgba, PAPER.repeat(9));
    bridge
        .0
        .borrow_mut()
        .soft
        .textures_mut()
        .insert_rgba(b"A", 2, 1, [OTHER, INK].concat());
    for step in [End(0), Create(0), Show(0, false), copy] {
        gfx.on_event(&(event(&table, 1, step)));
    }
    assert_eq!(capture.capture(&gfx, b"B").unwrap().unwrap().rgba, INK);
    assert!(gfx.copies().is_empty());
}

#[test]
fn cold_sheet_gpu() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    cold_sheet_cases(&mut Runner::new(true));
}

#[test]
fn cold_sheet_copy() {
    cold_sheet_cases(&mut Runner::new(false));
}

#[test]
fn cropped_glyph_chain() {
    cropped_glyph_cases(&mut Runner::new(false));
}

#[test]
fn glyph_on_unpainted_canvas() {
    for atlas in [BitmapAtlas(0xaabbcc), ColdBitmapAtlas(0xaabbcc)] {
        for second in [false, true] {
            for paint in [true, false] {
                let mut steps = vec![Canvas(0, (3, 3))];
                if paint {
                    steps.push(Modify(0, Paint(3, 0xff000000, None)));
                }
                steps.extend([atlas, BitmapTint(0x808080), BitmapDraw(0, 1, 1, second), Render]);
                let result = Runner::new(false).run((3, 3), 0, &steps);
                assert!(result.is_ok(), "{steps:?}: {result:?}");
            }
        }
    }
}

#[test]
fn page_clear_text_copy_cycle() {
    let steps = [
        Canvas(0, (3, 3)),
        Modify(0, Paint(3, 0xff0c2436, None)),
        Text(0, b'A', 0, 0),
        PageClear(0),
        Text(0, b'B', 1, 1),
        Copy(0, 1, false, None),
        PageClear(0),
        Render,
        End(0),
        Render,
        End(1),
        Render,
    ];
    Runner::new(false)
        .run((3, 3), 0, &steps)
        .unwrap_or_else(|err| panic!("{steps:?}: {err:?}"));
}

#[test]
fn stateful_sequences() {
    let tier = std::env::var("YU_MATRIX_TIER").unwrap_or_else(|_| "fixed".to_string());
    campaign::run(&tier);
}
