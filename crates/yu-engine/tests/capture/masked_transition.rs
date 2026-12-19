use std::sync::Arc;

use yu_gfx::CompositorFrame;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_render::soft::SoftRenderer;
use yu_render::soft::Surface;
use yu_render::soft::TextureStore;
use yu_test_support::evidence;

use crate::arg;
use crate::call;
use crate::screen_copy_table;
use crate::screen_crop::patch_store;

pub(super) fn masked_transition_store() -> TextureStore {
    let mut store = patch_store(&Surface::new(2, 2, [255; 4]));
    let mask = [0, 64, 128, 255].map(|b| [230, 11, b, 255]);
    store.insert_rgba(b"mask", 2, 2, mask.concat());
    store
}

pub(super) fn check_masked_transition(
    assets: Option<yu_gfx::ResidentAssets>,
    exact: bool,
    mut render: impl FnMut(&CompositorFrame) -> Arc<Surface>,
) {
    let table = screen_copy_table();
    let mut config = GfxConfig::new(Viewport::new(2, 2));
    config.clear = yu_gfx::Clear::explicit([0, 0, 0, 255]);
    let mut gfx = GfxState::new(table.clone(), config);
    let resident = assets.is_some();
    if let Some(assets) = assets {
        gfx.set_resident_assets(assets);
    }
    let cg = |key, value| arg(&table, "CG", key, value);
    for ev in [
        call(
            0,
            "CG",
            vec![
                cg("ID", Value::Str(b"hidden".to_vec())),
                cg("Z", Value::Int(0)),
                cg("FILE", Value::Str(b"mask".to_vec())),
                cg("A", Value::Int(0)),
            ],
        ),
        call(
            0,
            "CG",
            vec![
                cg("ID", Value::Str(b"src".to_vec())),
                cg("Z", Value::Int(0)),
                cg("FILE", Value::Str(b"patch".to_vec())),
                cg("TID", Value::Str(b"hidden".to_vec())),
                cg("TA", Value::Int(64)),
            ],
        ),
    ] {
        gfx.on_event(&ev);
    }
    let evidence = evidence!("render_compositor_vectors_game.flat.tsv");
    let base = "r2_cg_tid_ta_mask_pixels";
    let names = ["t0", "t128", "t128_horizontal", "t128_vertical", "t128_reverse", "t256"];
    let action_of = |name: &str| match name {
        "t128_horizontal" => Some("HORIZONTAL"),
        "t128_vertical" => Some("VERTICAL"),
        "t128_reverse" => Some("REVERSE"),
        _ => None,
    };
    for (i, name) in names.into_iter().enumerate() {
        let t = yu_test_support::evidence::int(yu_test_support::evidence::get(
            &evidence,
            &format!("{base}.{name}.progress"),
        ));
        let action = action_of(name);
        let mut expected = yu_test_support::evidence::nested_u8(yu_test_support::evidence::get(
            &evidence,
            &format!("{base}.{name}.pixels"),
        ));
        if !exact && name == "t128_reverse" {
            assert_eq!(expected[6], 96, "GPU residual vector moved; update the note");
            expected[6] = 97;
        }
        let frame = i as u64 + 1;
        for ev in [
            VmEvent::FrameStart { frame },
            call(
                frame,
                "CG",
                vec![cg("ID", Value::Str(b"src".to_vec())), cg("T", Value::Int(t))],
            ),
        ] {
            gfx.on_event(&ev);
        }
        if let Some(action) = action {
            gfx.on_event(
                &(call(
                    frame,
                    "CGACT",
                    vec![
                        arg(&table, "CGACT", "ID", Value::Str(b"hidden".to_vec())),
                        arg(&table, "CGACT", action, Value::Int(1)),
                    ],
                )),
            );
        }
        gfx.on_event(&(VmEvent::FrameEnd { frame }));
        if resident {
            assert!(gfx.images().is_empty(), "resident mask replay at frame {frame}");
        }
        let screen = render(&gfx.frame());
        assert_eq!(screen.rgba, expected, "frame={frame} T={t} action={action:?}");
    }
}

#[test]
pub(super) fn soft_masked_transition_pixels() {
    let mut renderer = SoftRenderer::new(masked_transition_store());
    for assets in [None, Some(renderer.textures().resident_assets())] {
        check_masked_transition(assets, true, |frame| renderer.render_frame(frame).surface);
    }
}

#[test]
pub(super) fn gpu_masked_transition_pixels() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
        masked_transition_store(),
        yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
    )
    .unwrap();
    renderer.set_defer_snapshots(true);
    for assets in [None, Some(renderer.textures_mut().resident_assets())] {
        check_masked_transition(assets, false, |frame| renderer.render_frame(frame).unwrap().surface);
    }
}
