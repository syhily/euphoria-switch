#![cfg(feature = "backend-wgpu")]

use std::rc::Rc;

use yu_gfx::BlendMode;
use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::MaskTransform;
use yu_gfx::Op;
use yu_gfx::Pass;
use yu_gfx::PassTarget;
use yu_gfx::TextureRef;
use yu_gfx::TransitionDraw;
use yu_gfx::Viewport;
use yu_render::core::TextureStore;
use yu_render::wgpu::WgpuRenderer;
use yu_test_support::soft::SoftRenderer;
use yu_vfs::MemSource;

fn texture(name: &[u8]) -> TextureRef {
    TextureRef::Asset(name.to_vec().into())
}

fn carry_frame(width: u32, height: u32, mode: BlendMode, masked: bool, seed: u8) -> (CompositorFrame, TextureStore) {
    let mut store = TextureStore::new(Box::new(MemSource::new()), vec![]);
    let count = (width * height) as usize;
    let (base, source) = if masked {
        (85, [85, 85, 85, 255])
    } else {
        (156, [40, 40, 40, 215])
    };
    let mut bg = [base, base, base, 255].repeat(count);
    bg[..3].fill(seed);
    store.insert_rgba(b"bg", width, height, bg);
    store.insert_rgba(b"fg", width, height, source.repeat(count));
    store.insert_rgba(b"mask", width, height, [2, 2, 2, 255].repeat(count));
    let bg = Rc::new(Layer {
        id: LayerId::new("bg"),
        texture: texture(b"bg"),
        ..Layer::default()
    });
    let fg = Rc::new(Layer {
        id: LayerId::new("fg"),
        texture: texture(b"fg"),
        blend: mode,
        alpha_aware: mode == BlendMode::Normal && !masked,
        ..Layer::default()
    });
    let draw = if masked {
        Op::Transition(TransitionDraw {
            layer: fg.clone(),
            from: fg.texture.clone(),
            to: Some(texture(b"mask")),
            to_base: None,
            fade: 0.0,
            t: 128,
            ta: 2,
            tid: None,
            from_layer: None,
            to_layer: None,
            mask_transform: MaskTransform {
                reverse: false,
                flip_h: false,
                flip_v: false,
            },
        })
    } else {
        Op::Layer(fg.clone())
    };
    let mut frame = CompositorFrame::new(1, Viewport::new(width, height));
    frame.passes.push(Pass {
        target: PassTarget::Screen,
        clear: Some(Clear::default_black()),
        ops: vec![Op::Layer(bg.clone()), draw],
    });
    frame.layers = vec![bg, fg];
    (frame, store)
}

#[test]
fn masked_carry_survives_segments_rows_and_odd_tails() {
    let Some(ctx) = crate::support::test_gpu_context() else {
        return;
    };
    let mut ctx = ctx;
    if let Some(dir) = std::env::var_os("YU_TEST_METALLIB_DIR") {
        ctx.metallib_dir = Some(dir.into());
    }
    for (width, height, seed, mode, masked) in [
        (18, 1, 87, BlendMode::Normal, true),
        (16, 1, 87, BlendMode::Normal, true),
        (18, 1, 85, BlendMode::Normal, true),
        (19, 5, 87, BlendMode::Normal, true),
        (2, 65, 87, BlendMode::Normal, true),
        (513, 7, 87, BlendMode::Normal, true),
        (1, 3, 87, BlendMode::Normal, true),
        (514, 5, 157, BlendMode::Screen, false),
        (513, 7, 157, BlendMode::Normal, false),
    ] {
        let fixture = || carry_frame(width, height, mode, masked, seed);
        let (frame, store) = fixture();
        let expected = SoftRenderer::new(store).render_frame(&frame);
        let mut renderer = WgpuRenderer::new_with_context(fixture().1, ctx.clone()).unwrap();
        let actual = renderer.render_frame(&frame).unwrap();
        assert_eq!(actual.surface.rgba.len(), expected.surface.rgba.len());
        if width == 18 && seed == 87 {
            assert_eq!(&expected.surface.rgba[64..68], &[86, 86, 86, 255]);
        }
        for (i, (cpu, gpu)) in expected
            .surface
            .rgba
            .chunks_exact(4)
            .zip(actual.surface.rgba.chunks_exact(4))
            .enumerate()
        {
            assert_eq!(cpu, gpu, "{width}x{height} seed={seed} pixel {i}");
        }
    }
}
