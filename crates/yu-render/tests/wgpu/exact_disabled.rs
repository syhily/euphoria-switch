#![cfg(feature = "backend-wgpu")]

use std::rc::Rc;

use yu_format::Codec;
use yu_gfx::BlendMode;
use yu_gfx::LayerId;
use yu_gfx::PassTarget;
use yu_gfx::SizeU32;
use yu_gfx::TextureRef;
use yu_gfx::Viewport;
use yu_gfx::layer::LayerKind;
use yu_render::core::RenderTuning;
use yu_render::core::TextureStore;
use yu_render::wgpu::WgpuRenderer;
use yu_vfs::MemSource;

fn render_one(exact_compute: bool) -> Option<Vec<u8>> {
    if !yu_render::wgpu::gpu_adapter_available() {
        return None;
    }
    let ctx = yu_render::wgpu::test_gpu_context().expect("gpu adapter available");
    let mut store = TextureStore::new(Box::new(MemSource::new(Codec::Cp932)), Codec::Cp932, Vec::new());
    let width = 64u32;
    let height = 64u32;
    let rgba = vec![220u8, 80, 40, 255]
        .into_iter()
        .cycle()
        .take((width * height * 4) as usize)
        .collect::<Vec<u8>>();
    store.insert_rgba(b"bg".as_slice(), width, height, rgba);

    let tuning = RenderTuning {
        exact_compute,
        pipeline_prewarm: false,
        text_gpu: false,
        ..RenderTuning::default()
    };
    let mut renderer = WgpuRenderer::new_with_context_and_tuning(store, ctx, tuning).ok()?;

    let mut frame = yu_gfx::CompositorFrame::new(1, Viewport::new(width, height));
    let mut pass = yu_gfx::Pass {
        target: PassTarget::Screen,
        clear: None,
        ops: Vec::new(),
    };
    let layer = yu_gfx::Layer {
        id: LayerId::new("bg"),
        alpha: 256,
        blend: BlendMode::Normal,
        kind: LayerKind::Image {
            size: Some(SizeU32 { width, height }),
        },
        texture: TextureRef::Asset(b"bg".to_vec().into()),
        ..Default::default()
    };
    let op = yu_gfx::Op::Layer(Rc::new(layer.clone()));
    pass.ops.push(op);
    frame.layers.push(Rc::new(layer));
    frame.passes.push(pass);

    let out = renderer.render_frame(&frame).unwrap();
    Some(out.surface.rgba.clone())
}

#[test]
fn disabling_exact_compute_uses_fragment_quad_path() {
    let Some(pixels) = render_one(false) else {
        return;
    };
    let nonblack = pixels
        .chunks_exact(4)
        .filter(|p| p[0] > 200 && p[1] > 40 && p[2] > 20)
        .count();
    assert!(
        nonblack > (64 * 64) as usize * 90 / 100,
        "quad render should fill the screen: nonblack={nonblack}"
    );
}
