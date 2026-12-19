use std::rc::Rc;

use yu_format::Codec;
use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::LayerKind;
use yu_gfx::Op;
use yu_gfx::Pass;
use yu_gfx::PassTarget;
use yu_gfx::SizeU32;
use yu_gfx::TextureRef;
use yu_gfx::Viewport;
use yu_render::core::RenderTuning;
use yu_render::core::TextureStore;
use yu_render::soft::render::SoftRenderer;
use yu_vfs::MemSource;

#[test]
fn skipped_missing_asset_preserves_code_and_structured_diag() {
    let textures = TextureStore::new_with_tuning(
        Box::new(MemSource::new(Codec::Cp932)),
        Codec::Cp932,
        Vec::new(),
        RenderTuning::default(),
    );
    let mut renderer = SoftRenderer::new_with_tuning(textures, RenderTuning::default());
    let missing: std::sync::Arc<[u8]> = std::sync::Arc::from(&b"missing_asset_xyzzy.png"[..]);
    let layer = Layer {
        id: LayerId::new(b"missing-layer"),
        seq: 1,
        kind: LayerKind::Image {
            size: Some(SizeU32 { width: 4, height: 4 }),
        },
        texture: TextureRef::Asset(missing),
        transform: yu_gfx::layer::Transform {
            x: 0.0,
            y: 0.0,
            affine: Default::default(),
        },
        ..Default::default()
    };
    let mut frame = CompositorFrame::new(1, Viewport::new(8, 8));
    frame.clear = Clear::explicit([0, 0, 0, 255]);
    frame.passes.push(Pass {
        target: PassTarget::Screen,
        clear: None,
        ops: vec![Op::Layer(Rc::new(layer))],
    });

    let output = renderer.render_frame(&frame);
    assert_eq!(output.report.ops_drawn, 0);
    assert_eq!(output.report.skipped_ops_total, 1);
    let skipped = &output.report.skipped[0];
    assert_eq!(skipped.reason, yu_render::core::texture::code::MISSING);
    assert!(
        output
            .report
            .diags
            .iter()
            .any(|d| d.code == skipped.reason && !d.detail.is_empty()),
        "report must carry the structured Diag alongside its short code"
    );
}
