use yu_gfx::GfxConfig;
use yu_gfx::Viewport;
use yu_gfx::state::GfxState;
use yu_model::event::VmEvent::FrameEnd;
use yu_model::event::VmEvent::FrameStart;
use yu_model::value::Value;
use yu_test_support::soft::Surface;
use yu_test_support::soft::TextureStore;
use yu_vfs::MemSource;

use crate::arg;
use crate::call;
use crate::screen_copy_table;

const MERGED: [u8; 4] = [127, 0, 127, 255];

const HALF_RED_OVER_BLACK: [u8; 4] = [128, 0, 0, 255];

fn store() -> TextureStore {
    let mut store = TextureStore::new(Box::new(MemSource::new()), Vec::new());
    store.insert_rgba_with_alpha_channel(b"a", 1, 1, vec![255, 0, 0, 128]);
    store.insert_rgba(b"b", 1, 1, vec![0, 0, 255, 255]);
    store
}

fn merged_layers() -> GfxState {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(2, 1)));
    let mut events = Vec::new();
    for (id, file, z, x) in [("A", "a", 10, 1), ("B", "b", 20, 0)] {
        events.push(call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(id.as_bytes().to_vec())),
                arg(&table, "CG", "FILE", Value::Str(file.as_bytes().to_vec())),
                arg(&table, "CG", "Z", Value::Int(z)),
                arg(&table, "CG", "X", Value::Int(x)),
                arg(&table, "CG", "Y", Value::Int(0)),
            ],
        ));
    }
    events.push(call(
        1,
        "CGACT",
        vec![
            arg(&table, "CGACT", "ID", Value::Str(b"A".to_vec())),
            arg(&table, "CGACT", "ID2", Value::Str(b"B".to_vec())),
            arg(&table, "CGACT", "MERGE", Value::Int(1)),
        ],
    ));
    events.push(FrameEnd { frame: 1 });
    for event in events {
        gfx.on_event(&event);
    }
    assert!(!gfx.images().is_empty(), "asset merges must stay in the replay log");
    gfx
}

fn swap_and_restore_positions(gfx: &mut GfxState) {
    let table = screen_copy_table();
    let mut events = vec![FrameStart { frame: 2 }];
    events.push(call(
        2,
        "CGACT",
        vec![
            arg(&table, "CGACT", "ID", Value::Str(b"A".to_vec())),
            arg(&table, "CGACT", "ID2", Value::Str(b"B".to_vec())),
            arg(&table, "CGACT", "SWAP2", Value::Int(1)),
        ],
    ));
    for (id, x) in [("A", 1), ("B", 0)] {
        events.push(call(
            2,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(id.as_bytes().to_vec())),
                arg(&table, "CG", "X", Value::Int(x)),
            ],
        ));
    }
    events.push(FrameEnd { frame: 2 });
    for event in events {
        gfx.on_event(&event);
    }
}

fn assert_pixels(surface: &Surface, at_b: [u8; 4], at_a: [u8; 4], step: &str) {
    assert_eq!(surface.rgba[0..4], at_b, "{step}: B at x=0");
    assert_eq!(surface.rgba[4..8], at_a, "{step}: A at x=1");
}

#[test]
fn swap_moves_replayed_pixels_with_the_layer_identity_soft() {
    let mut gfx = merged_layers();
    let mut renderer = yu_test_support::soft::SoftRenderer::new(store());
    let first = renderer.render_frame(&gfx.frame()).surface;
    assert_pixels(&first, MERGED, HALF_RED_OVER_BLACK, "merged");

    swap_and_restore_positions(&mut gfx);
    let second = renderer.render_frame(&gfx.frame()).surface;
    assert_pixels(&second, HALF_RED_OVER_BLACK, MERGED, "swapped");
}

#[test]
fn swap_moves_replayed_pixels_with_the_layer_identity_gpu() {
    if !crate::gpu_adapter_available() {
        return;
    }
    let mut gfx = merged_layers();
    let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
        store(),
        crate::test_gpu_context().expect("gpu adapter available"),
    )
    .expect("renderer");
    for _ in 0..2 {
        let first = renderer.render_frame(&gfx.frame()).expect("render merged");
        assert_pixels(&first.surface, MERGED, HALF_RED_OVER_BLACK, "merged");
    }

    swap_and_restore_positions(&mut gfx);
    for _ in 0..2 {
        let second = renderer.render_frame(&gfx.frame()).expect("render swapped");
        assert_pixels(&second.surface, HALF_RED_OVER_BLACK, MERGED, "swapped");
    }
}
