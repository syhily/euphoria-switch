use yu_engine::capture::GfxCapture;
use yu_format::Codec;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::LayerCapture;
use yu_gfx::TextureRef;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_render::wgpu::WgpuRenderer;
use yu_vfs::SharedMem;

use crate::arg;
use crate::matrix::Change::Paint;
use crate::matrix::NAMES;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::Copy;
use crate::matrix::Step::Create;
use crate::matrix::Step::End;
use crate::matrix::Step::Modify;
use crate::matrix::Step::Render;
use crate::matrix::Step::Scale;
use crate::matrix::Step::ScaleTo;
use crate::matrix::Step::Show;
use crate::matrix::Step::Swap;
use crate::matrix::affine;
use crate::matrix::blend;
use crate::matrix::cases_composite::composite_alpha_cases;
use crate::matrix::cases_copy::cold_full_copy_cases;
use crate::matrix::cases_copy::size4_direct_cases;
use crate::matrix::cases_deferred::interleaved_draws;
use crate::matrix::cases_mask::parameterized;
use crate::matrix::cases_nested::nested_cases;
use crate::matrix::cases_nested::picture_cases;
use crate::matrix::cases_nested::unchanged_screen_cases;
use crate::matrix::cold_sheet::cold_sheet_cases;
use crate::matrix::cold_sheet::cropped_glyph_cases;
use crate::matrix::fixtures::fixture;
use crate::matrix::fixtures::reference_scale;
use crate::matrix::merge;
use crate::matrix::region;
use crate::matrix::runner::Runner;
use crate::matrix::seeds::run_seed;
use crate::matrix::step::check_report;
use crate::matrix::step::check_state;
use crate::matrix::step::empty_store;
use crate::matrix::step_event::event;
use crate::matrix::text;
use crate::matrix::transition;
use crate::resident_copy::NoLookup;
use crate::screen_copy_table;

#[test]
fn last_reader_releases_copies_from_an_earlier_frame() {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    for step in [
        Create(0),
        Copy(0, 1, true, None),
        Copy(1, 2, false, None),
        End(1),
        Render,
    ] {
        gfx.consume_events(&[event(&table, 1, step)]);
    }
    assert_eq!(gfx.copies().len(), 2);
    gfx.consume_events(&[
        VmEvent::FrameStart { frame: 2 },
        event(&table, 2, End(2)),
        event(&table, 2, Render),
    ]);
    assert!(gfx.copies().is_empty(), "orphaned copies: {}", gfx.copies().len());
}

#[test]
fn hidden_scaled_surface_uploads_only_when_read() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(5, 4)));
    let mut gpu = WgpuRenderer::new_with_context(
        empty_store(),
        yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
    )
    .unwrap();
    gpu.set_defer_snapshots(true);
    let input = fixture(3, 3, 42, 0);
    let expected = reference_scale(&input, (3, 3), (5, 4), true, None);
    gpu.textures_mut().insert_rgba(b"A", 3, 3, input);
    gfx.set_resident_assets(gpu.textures().resident_assets());
    let mut capture = GfxCapture::new(empty_store(), SharedMem::new(Codec::Cp932));
    for step in [
        Create(0),
        ScaleTo(0, 1, (5, 4), true, None),
        Show(1, false),
        End(0),
        Render,
    ] {
        gfx.consume_events(&[event(&table, 1, step)]);
    }
    let layer = gfx.layer(&yu_gfx::path::normalize(b"B", None, false).path).unwrap();
    let TextureRef::Snapshot(id) = layer.texture else {
        panic!("expected a frozen scale")
    };
    for (frame, visible) in [(1, false), (2, true), (3, false), (4, true)] {
        if frame > 1 {
            gfx.consume_events(&[
                VmEvent::FrameStart { frame },
                event(&table, frame, Show(1, visible)),
                event(&table, frame, Render),
            ]);
        }
        check_state(&gfx).unwrap();
        check_report(&gpu.render_frame_streaming(&gfx.frame()).unwrap().report).unwrap();
        gpu.refresh_snapshot_registry();
        assert_eq!(gpu.has_snapshot(id), visible, "frame={frame}");
        if frame == 1 {
            assert_eq!(gpu.texture_inventory().asset_upload_bytes, 0);
        }
        if visible {
            assert_eq!(gpu.read_snapshot(id).unwrap().rgba, expected);
        }
        assert_eq!(capture.capture(&gfx, b"B").unwrap().unwrap().rgba, expected);
    }
}

#[test]
fn cross_scale_changes_pixels_but_preserves_target_file() {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    let mut store = empty_store();
    for (i, key) in NAMES.iter().take(2).enumerate() {
        store.insert_rgba(key, 3, 3, fixture(3, 3, 42, i));
    }
    gfx.set_resident_assets(store.resident_assets());
    let steps = [
        Create(0),
        Create(1),
        ScaleTo(0, 1, (6, 6), false, None),
        End(0),
        Copy(1, 2, false, None),
        ScaleTo(1, 3, (6, 6), true, None),
    ];
    for step in steps {
        gfx.consume_events(&[event(&table, 1, step)]);
        check_state(&gfx).unwrap();
    }
    for (i, file) in [(1, b"B".as_slice()), (2, b"B"), (3, b"")] {
        let query = |key| {
            gfx.query_info_with(
                "CGINFO",
                &[
                    arg(&table, "CGINFO", "ID", Value::Str(NAMES[i].to_vec())),
                    arg(&table, "CGINFO", key, Value::Int(1)),
                ],
                Some(&mut NoLookup),
            )
            .unwrap()
        };
        assert_eq!(query("MFILE"), Value::Str(file.to_vec()));
        assert_eq!(query("COLOR"), Value::Int(0x2ab538));
    }
}

#[test]
fn paint_queries_follow_the_current_surface_before_render() {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    let mut store = empty_store();
    store.insert_rgba(b"A", 3, 3, fixture(3, 3, 42, 0));
    gfx.set_resident_assets(store.resident_assets());
    for (create, file) in [(Create(0), b"A".to_vec()), (Canvas(0, (3, 3)), vec![])] {
        gfx.consume_events(&[event(&table, 1, create)]);
        for (change, expected) in [
            (Paint(3, 0x823591ec, None), 0x3591ec),
            (Paint(1, 0x090807, Some([0, 0, 0, 0])), 0x090807),
            (Paint(2, 12, Some([0, 0, 1, 1])), 0x090807),
        ] {
            gfx.consume_events(&[event(&table, 1, Modify(0, change))]);
            check_state(&gfx).unwrap();
            let query = |key| {
                gfx.query_info_with(
                    "CGINFO",
                    &[
                        arg(&table, "CGINFO", "ID", Value::Str(b"A".to_vec())),
                        arg(&table, "CGINFO", key, Value::Int(1)),
                    ],
                    Some(&mut NoLookup),
                )
                .unwrap()
            };
            assert_eq!(query("COLOR"), Value::Int(expected));
            assert_eq!(query("MFILE"), Value::Str(file.clone()));
            assert_eq!(query("SX"), Value::Int(3));
        }
        gfx.consume_events(&[event(&table, 1, End(0))]);
    }
}

#[test]
fn region_scale_samples_neighbors_and_zero_fills_out_of_range() {
    let input = [[0, 16, 32, 0], [80, 96, 112, 64], [240, 224, 208, 192]].concat();
    for (rect, linear, expected) in [
        ([1, 0, 1, 0], true, [[80, 96, 112, 64]; 2]),
        ([-1, 0, 0, 0], false, [[0; 4], [0, 16, 32, 0]]),
        ([2, 0, 3, 0], true, [[240, 224, 208, 192], [0; 4]]),
    ] {
        assert_eq!(
            reference_scale(&input, (3, 1), (2, 1), linear, Some(rect)),
            expected.concat(),
            "rect={rect:?} linear={linear}"
        );
    }
    let mut runner = Runner::new(false);
    for linear in [false, true] {
        let span = Some([i32::MIN as i64, 0, i32::MAX as i64, 2]);
        runner
            .run((3, 3), 42, &[Create(0), Scale(0, (3, 3), linear, span), Render])
            .unwrap();
    }
}

#[test]
fn swap_keeps_scaled_dimensions_with_pixels() {
    let steps = [
        Create(0),
        Copy(0, 1, true, None),
        Copy(0, 2, false, Some([1, 0, 2, 2])),
        Scale(1, (4, 6), false, None),
        Swap(1, 2),
        Render,
        End(1),
        Render,
    ];
    Runner::new(false).run((3, 3), 42, &steps).unwrap();
}

#[test]
fn command_oracle() {
    parameterized(&mut Runner::new(false));
}

#[test]
fn gpu_command_oracle() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let mut runner = Runner::new(true);
    parameterized(&mut runner);
    cropped_glyph_cases(&mut runner);
    cold_sheet_cases(&mut runner);
    unchanged_screen_cases(&mut runner);
    picture_cases(&mut runner, false);
    picture_cases(&mut runner, true);
    nested_cases(&mut runner);
    composite_alpha_cases(&mut runner);
    blend::cases(&mut runner);
    affine::cases(&mut runner);
    text::cases(&mut runner);
    transition::cases(&mut runner);
    region::cases(&mut runner);
    size4_direct_cases(&mut runner);
    cold_full_copy_cases(&mut runner);
    merge::glyph_cases(&mut runner);
    interleaved_draws(&mut runner);
    for seed in 0..32 {
        run_seed(&mut runner, seed);
    }
}
