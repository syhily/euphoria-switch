use yu_format::Codec;
use yu_gfx::CompositorFrame;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_render::soft::SoftRenderer;
use yu_render::soft::Surface;
use yu_render::soft::TextureStore;
use yu_vfs::MemSource;

use crate::arg;
use crate::call;
use crate::screen_copy_table;

pub(super) fn compositor_oracle_scenario() -> (TextureStore, CompositorFrame, CompositorFrame) {
    let table = screen_copy_table();
    let mut store = TextureStore::new(Box::new(MemSource::new(Codec::Cp932)), Codec::Cp932, Vec::new());
    store.insert_rgba(b"red", 2, 2, [200, 10, 20, 255].repeat(4));
    store.insert_rgba(b"green", 2, 2, [20, 200, 10, 255].repeat(4));
    store.insert_rgba(b"blue", 2, 2, [10, 20, 200, 255].repeat(4));
    store.insert_rgba(b"bg", 4, 4, [10, 50, 200, 255].repeat(16));
    store.insert_rgba(
        b"quad4",
        2,
        2,
        vec![1, 1, 1, 255, 2, 2, 2, 255, 3, 3, 3, 255, 4, 4, 4, 255],
    );
    store.insert_rgba(
        b"overhang",
        2,
        2,
        vec![92, 91, 90, 255, 95, 94, 93, 255, 98, 97, 96, 255, 101, 100, 99, 255],
    );

    let mut gfx_z = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(2, 2)));
    for (id, file, z) in [("A", "red", 10), ("B", "green", 20), ("C", "blue", 20)] {
        gfx_z.on_event(
            &(call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(id.as_bytes().to_vec())),
                    arg(&table, "CG", "FILE", Value::Str(file.as_bytes().to_vec())),
                    arg(&table, "CG", "Z", Value::Int(z)),
                    arg(&table, "CG", "E", Value::Int(1)),
                ],
            )),
        );
    }
    for ev in [
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"A".to_vec())),
                arg(&table, "CG", "Z", Value::Int(20)),
            ],
        ),
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"B".to_vec())),
                arg(&table, "CG", "Z", Value::Int(20)),
            ],
        ),
    ] {
        gfx_z.on_event(&ev);
    }
    gfx_z.on_event(&(VmEvent::FrameEnd { frame: 1 }));
    let frame_z = gfx_z.frame();

    let mut gfx_g = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(4, 4)));
    for ev in [
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"BG".to_vec())),
                arg(&table, "CG", "FILE", Value::Str(b"bg".to_vec())),
                arg(&table, "CG", "Z", Value::Int(10)),
                arg(&table, "CG", "E", Value::Int(1)),
            ],
        ),
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"G/".to_vec())),
                arg(&table, "CG", "Z", Value::Int(20)),
                arg(&table, "CG", "E", Value::Int(1)),
                arg(&table, "CG", "X", Value::Int(1)),
                arg(&table, "CG", "Y", Value::Int(1)),
                arg(&table, "CG", "SX", Value::Int(2)),
                arg(&table, "CG", "SY", Value::Int(2)),
            ],
        ),
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"G/C".to_vec())),
                arg(&table, "CG", "FILE", Value::Str(b"quad4".to_vec())),
                arg(&table, "CG", "Z", Value::Int(5)),
                arg(&table, "CG", "E", Value::Int(1)),
                arg(&table, "CG", "X", Value::Int(-1)),
                arg(&table, "CG", "Y", Value::Int(-1)),
            ],
        ),
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"OV".to_vec())),
                arg(&table, "CG", "FILE", Value::Str(b"overhang".to_vec())),
                arg(&table, "CG", "Z", Value::Int(30)),
                arg(&table, "CG", "E", Value::Int(1)),
                arg(&table, "CG", "X", Value::Int(3)),
                arg(&table, "CG", "Y", Value::Int(3)),
            ],
        ),
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"HID_E".to_vec())),
                arg(&table, "CG", "FILE", Value::Str(b"red".to_vec())),
                arg(&table, "CG", "Z", Value::Int(40)),
                arg(&table, "CG", "E", Value::Int(0)),
            ],
        ),
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"HID_A".to_vec())),
                arg(&table, "CG", "FILE", Value::Str(b"red".to_vec())),
                arg(&table, "CG", "Z", Value::Int(41)),
                arg(&table, "CG", "E", Value::Int(1)),
                arg(&table, "CG", "A", Value::Int(0)),
            ],
        ),
    ] {
        gfx_g.on_event(&ev);
    }
    gfx_g.on_event(&(VmEvent::FrameEnd { frame: 1 }));
    let frame_g = gfx_g.frame();
    (store, frame_z, frame_g)
}

pub(super) fn assert_compositor_oracle_pixels(surface_z: &Surface, surface_g: &Surface) {
    assert_eq!(surface_z.pixel(0, 0), Some([20, 200, 10, 255]));
    assert_eq!(surface_g.pixel(0, 0), Some([10, 50, 200, 255]));
    assert_eq!(surface_g.pixel(1, 1), Some([4, 4, 4, 255]));
    assert_eq!(surface_g.pixel(2, 1), Some([0, 0, 0, 255]));
    assert_eq!(surface_g.pixel(1, 2), Some([0, 0, 0, 255]));
    assert_eq!(surface_g.pixel(2, 2), Some([0, 0, 0, 255]));
    assert_eq!(surface_g.pixel(3, 3), Some([92, 91, 90, 255]));
}

#[test]
pub(super) fn compositor_oracle_z_reinsert_group_opaque_and_clipping_soft() {
    let (store, frame_z, frame_g) = compositor_oracle_scenario();
    let mut renderer = SoftRenderer::new(store);
    let out_z = renderer.render_frame(&frame_z).surface;
    let out_g = renderer.render_frame(&frame_g).surface;
    assert_compositor_oracle_pixels(&out_z, &out_g);
}

#[test]
pub(super) fn compositor_oracle_z_reinsert_group_opaque_and_clipping_gpu() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let (store, frame_z, frame_g) = compositor_oracle_scenario();
    let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
        store,
        yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
    )
    .unwrap();
    let out_z = renderer.render_frame(&frame_z).unwrap().surface;
    let out_g = renderer.render_frame(&frame_g).unwrap().surface;
    assert_compositor_oracle_pixels(&out_z, &out_g);
}
