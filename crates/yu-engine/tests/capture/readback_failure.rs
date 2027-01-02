use std::cell::RefCell;
use std::rc::Rc;

use yu_engine::capture::GfxCapture;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::LayerCapture;
use yu_gfx::Pixels;
use yu_gfx::Viewport;
use yu_gfx::surface::ResidentAssets;
use yu_gfx::surface::Texture;
use yu_model::value::Value;
use yu_render::core::TextureStore;
use yu_render::driver::FrameRenderer;
use yu_render::wgpu::WgpuRenderer;
use yu_vfs::MemSource;

use crate::arg;
use crate::call;
use crate::screen_copy_table;

fn empty_store() -> TextureStore {
    TextureStore::new(Box::new(MemSource::new()), Vec::new())
}

#[test]
pub(super) fn save_on_a_released_sink_fails_instead_of_capturing_transparent_pixels() {
    if !crate::gpu_adapter_available() {
        return;
    }
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(4, 4)));
    let assets = ResidentAssets::default();
    let tile = Pixels::new(Texture {
        width: 4,
        height: 4,
        rgba: (0..16).flat_map(|i| [i * 3, 255 - i * 3, i, 255]).collect(),
    });
    assets.publish(Rc::from(&b"t.png"[..]), &tile);
    gfx.assets.set_resident_assets(assets);
    let state = Rc::new(RefCell::new(gfx));
    let mut renderer =
        WgpuRenderer::new_with_context(empty_store(), crate::test_gpu_context().expect("gpu adapter available"))
            .unwrap();
    assert!(FrameRenderer::install_surface_sink(&mut renderer, &state));
    for ev in [
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"T".to_vec())),
                arg(&table, "CG", "FILE", Value::Str(b"t.png".to_vec())),
                arg(&table, "CG", "Z", Value::Int(1)),
            ],
        ),
        call(
            1,
            "CGACT",
            vec![
                arg(&table, "CGACT", "ID", Value::Str(b"T".to_vec())),
                arg(&table, "CGACT", "RECTPAINT3", Value::Int(1)),
                arg(&table, "CGACT", "SET", Value::Int(0xff00_00ff)),
                arg(&table, "CGACT", "X", Value::Int(1)),
                arg(&table, "CGACT", "Y", Value::Int(1)),
                arg(&table, "CGACT", "X2", Value::Int(2)),
                arg(&table, "CGACT", "Y2", Value::Int(2)),
            ],
        ),
    ] {
        state.borrow_mut().on_event(&ev);
    }
    assert_eq!(renderer.surface_sink_stats().map(|stats| stats.executed), Some(1));
    assert!(
        FrameRenderer::install_surface_sink(&mut renderer, &state),
        "reinstalling the sink retires the sink that produced the version"
    );
    let mut capture = GfxCapture::new(empty_store());
    let diag = capture
        .capture(&mut state.borrow_mut(), b"T")
        .expect_err("the producing sink is gone");
    assert_eq!(diag.code, "gpu.surface_sink.released");
    assert!(
        capture.capture(&mut state.borrow_mut(), b"T").is_err(),
        "nothing cached the fallback"
    );
}

#[test]
pub(super) fn transition_on_a_released_sink_keeps_the_old_version() {
    if !crate::gpu_adapter_available() {
        return;
    }
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(4, 4)));
    let assets = ResidentAssets::default();
    let tile = Pixels::new(Texture {
        width: 4,
        height: 4,
        rgba: (0..16).flat_map(|i| [i * 3, 255 - i * 3, i, 255]).collect(),
    });
    assets.publish(Rc::from(&b"t.png"[..]), &tile);
    gfx.assets.set_resident_assets(assets);
    let state = Rc::new(RefCell::new(gfx));
    let mut renderer =
        WgpuRenderer::new_with_context(empty_store(), crate::test_gpu_context().expect("gpu adapter available"))
            .unwrap();
    assert!(FrameRenderer::install_surface_sink(&mut renderer, &state));
    let cg = |id: &str, file: &str, z: i64, size: Option<(i64, i64)>| {
        let mut args = vec![
            arg(&table, "CG", "ID", Value::Str(id.as_bytes().to_vec())),
            arg(&table, "CG", "FILE", Value::Str(file.as_bytes().to_vec())),
            arg(&table, "CG", "Z", Value::Int(z)),
        ];
        if let Some((sx, sy)) = size {
            args.push(arg(&table, "CG", "SX", Value::Int(sx)));
            args.push(arg(&table, "CG", "SY", Value::Int(sy)));
        }
        call(1, "CG", args)
    };
    for ev in [
        cg("T", "t.png", 1, None),
        cg("U", "t.png", 2, None),
        cg("OUT", "", 3, Some((4, 4))),
        call(
            1,
            "CGACT",
            vec![
                arg(&table, "CGACT", "ID", Value::Str(b"T".to_vec())),
                arg(&table, "CGACT", "RECTPAINT3", Value::Int(1)),
                arg(&table, "CGACT", "SET", Value::Int(0xff00_00ff)),
                arg(&table, "CGACT", "X", Value::Int(1)),
                arg(&table, "CGACT", "Y", Value::Int(1)),
                arg(&table, "CGACT", "X2", Value::Int(2)),
                arg(&table, "CGACT", "Y2", Value::Int(2)),
            ],
        ),
    ] {
        state.borrow_mut().on_event(&ev);
    }
    let out = yu_gfx::path::normalize(b"OUT", None, false).path;
    let before = state.borrow().surfaces.surface_version(&out).map(|version| version.id);
    assert!(
        FrameRenderer::install_surface_sink(&mut renderer, &state),
        "reinstalling the sink retires the sink that produced T's version"
    );
    state.borrow_mut().on_event(&call(
        1,
        "CGACT",
        vec![
            arg(&table, "CGACT", "ID", Value::Str(b"T".to_vec())),
            arg(&table, "CGACT", "ID2", Value::Str(b"U".to_vec())),
            arg(&table, "CGACT", "ID3", Value::Str(b"OUT".to_vec())),
            arg(&table, "CGACT", "TRANSITION", Value::Int(1)),
            arg(&table, "CGACT", "SET", Value::Int(100)),
        ],
    ));
    assert_eq!(
        state.borrow().surfaces.surface_version(&out).map(|version| version.id),
        before,
        "a transition that could not read its gpu source publishes nothing"
    );
    assert!(
        state
            .borrow()
            .diag
            .diagnostics()
            .iter()
            .any(|diag| diag.code == "gpu.surface_sink.released"),
        "{:?}",
        state.borrow().diag.diagnostics()
    );
}
