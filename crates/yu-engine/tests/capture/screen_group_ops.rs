use yu_format::Codec;
use yu_gfx::CompositorFrame;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::SizeU32;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_render::soft::SoftRenderer;
use yu_render::soft::Surface;
use yu_render::soft::TextureStore;
use yu_test_support::evidence;
use yu_vfs::MemSource;

use crate::arg;
use crate::call;
use crate::cgact_transition::cgact_transition_store;
use crate::screen_copy_table;

pub(super) fn screen_group_image_op_state() -> GfxState {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(1, 1)));
    gfx.set_asset_size(b"transition-a", SizeU32 { width: 1, height: 1 });
    for ev in [
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"SRC".to_vec())),
                arg(&table, "CG", "Z", Value::Int(0)),
                arg(&table, "CG", "FILE", Value::Str(b"transition-a".to_vec())),
                arg(&table, "CG", "E", Value::Int(1)),
            ],
        ),
        call(
            1,
            "CGACT",
            vec![
                arg(&table, "CGACT", "ID", Value::Str(b":/W0/".to_vec())),
                arg(&table, "CGACT", "RECTPAINT3", Value::Int(1)),
                arg(&table, "CGACT", "SET", Value::Int(0xffff0000)),
            ],
        ),
        call(
            1,
            "CGACT",
            vec![
                arg(&table, "CGACT", "ID", Value::Str(b":/W0/".to_vec())),
                arg(&table, "CGACT", "ROTATION", Value::Int(1)),
                arg(&table, "CGACT", "SET", Value::Int(90)),
            ],
        ),
    ] {
        gfx.on_event(&ev);
    }
    gfx
}

pub(super) fn check_screen_group_image_ops(frame: &CompositorFrame, surface: &Surface) {
    assert_eq!(surface.rgba, [0, 0, 255, 255]);
    assert_eq!(
        frame
            .diagnostics
            .iter()
            .filter(|diag| diag.code == yu_gfx::error::code::IMAGEOP_UNSUPPORTED)
            .count(),
        1,
        "identical unsupported group writes share one diagnostic"
    );
}

#[test]
pub(super) fn soft_screen_group_image_ops_preserve_visible_layers() {
    let mut renderer = SoftRenderer::new(cgact_transition_store());
    let gfx = screen_group_image_op_state();
    let out = renderer.render_frame(&gfx.frame());
    check_screen_group_image_ops(&gfx.frame(), &out.surface);
}

#[test]
pub(super) fn empty_visible_group_covers_its_parent_with_black() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::ints;

    let evidence = evidence!("render_compositor_vectors.flat.tsv");
    let expected: Vec<[u8; 4]> = ints(get(&evidence, "r1_r2_nested_group_and_flag7e.empty_group_root_pixels"))
        .chunks(4)
        .map(|px| std::array::from_fn(|c| px[c] as u8))
        .collect();
    let table = screen_copy_table();
    let mut store = TextureStore::new(Box::new(MemSource::new(Codec::Cp932)), Codec::Cp932, Vec::new());
    store.insert_rgba(b"gray", 2, 2, [100, 100, 100, 255].repeat(4));
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(2, 2)));
    gfx.set_resident_assets(store.resident_assets());
    gfx.set_asset_size(b"gray", SizeU32 { width: 2, height: 2 });
    for ev in [
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"BG".to_vec())),
                arg(&table, "CG", "FILE", Value::Str(b"gray".to_vec())),
                arg(&table, "CG", "Z", Value::Int(0)),
                arg(&table, "CG", "E", Value::Int(1)),
            ],
        ),
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"G/".to_vec())),
                arg(&table, "CG", "Z", Value::Int(1)),
                arg(&table, "CG", "SX", Value::Int(1)),
                arg(&table, "CG", "SY", Value::Int(1)),
                arg(&table, "CG", "X", Value::Int(0)),
                arg(&table, "CG", "Y", Value::Int(0)),
                arg(&table, "CG", "E", Value::Int(1)),
            ],
        ),
        VmEvent::FrameEnd { frame: 1 },
    ] {
        gfx.on_event(&ev);
    }
    let frame = gfx.frame();
    let group = yu_gfx::path::normalize(b"G/", None, false).path;
    assert!(
        frame
            .passes
            .iter()
            .any(|pass| { matches!(&pass.target, yu_gfx::PassTarget::Offscreen(id) if *id == group) }),
        "the empty group keeps its offscreen canvas"
    );
    let out = SoftRenderer::new(store).render_frame(&frame);
    let report = &out.report;
    assert!(
        report.skipped_ops_total == 0 && report.failed_targets.is_empty() && report.missing_assets.is_empty(),
        "{report:?}"
    );
    for (n, px) in expected.into_iter().enumerate() {
        let got = out.surface.pixel((n % 2) as u32, (n / 2) as u32).unwrap();
        assert_eq!(&got[..3], &px[..3], "pixel {n}");
    }
}

#[test]
pub(super) fn gpu_screen_group_image_ops_preserve_visible_layers() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
        cgact_transition_store(),
        yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
    )
    .unwrap();
    let gfx = screen_group_image_op_state();
    let out = renderer.render_frame(&gfx.frame()).unwrap();
    check_screen_group_image_ops(&gfx.frame(), &out.surface);
}
