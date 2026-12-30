#![cfg(feature = "backend-wgpu")]

use std::rc::Rc;

use yu_gfx::BlendMode;
use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::Pass;
use yu_gfx::PassTarget;
use yu_gfx::SizeU32;
use yu_gfx::TextureRef;
use yu_gfx::Viewport;
use yu_gfx::layer::LayerKind;
use yu_render::core::RenderTuning;
use yu_render::core::TextureStore;
use yu_render::wgpu::GpuContext;
use yu_render::wgpu::WgpuRenderer;
use yu_render::wgpu::readback::dump_texture;
use yu_vfs::MemSource;

const WIDTH: u32 = 40;
const HEIGHT: u32 = 24;

fn solid(rgba: [u8; 4]) -> Vec<u8> {
    rgba.repeat((WIDTH * HEIGHT) as usize)
}

fn store() -> TextureStore {
    let mut store = TextureStore::new(Box::new(MemSource::new()), vec![]);
    store.insert_rgba(b"bg", WIDTH, HEIGHT, solid([200, 40, 60, 255]));
    store.insert_rgba(b"fg", WIDTH, HEIGHT, solid([30, 220, 90, 255]));
    store.insert_rgba(b"top", WIDTH, HEIGHT, solid([20, 30, 240, 255]));
    store
}

fn layer(id: &str, key: &[u8], alpha: i16) -> Rc<Layer> {
    Rc::new(Layer {
        id: LayerId::new(id),
        texture: TextureRef::Asset(key.to_vec().into()),
        blend: BlendMode::Normal,
        alpha,
        kind: LayerKind::Image {
            size: Some(SizeU32 {
                width: WIDTH,
                height: HEIGHT,
            }),
        },
        ..Layer::default()
    })
}

fn frame(id: u64, layers: &[Rc<Layer>]) -> CompositorFrame {
    let mut frame = CompositorFrame::new(id, Viewport::new(WIDTH, HEIGHT));
    frame.clear = Clear::default_black();
    frame.passes.push(Pass {
        target: PassTarget::Screen,
        clear: Some(Clear::default_black()),
        ops: layers.iter().cloned().map(yu_gfx::Op::Layer).collect(),
    });
    frame.layers = layers.to_vec();
    frame
}

fn tuning(prefix_reuse: bool) -> RenderTuning {
    RenderTuning {
        exact_carry_relaxed: true,
        raster_simple_layers: true,
        screen_prefix_reuse: prefix_reuse,
        ..RenderTuning::default()
    }
}

struct Pair {
    ctx: GpuContext,
    reuse: WgpuRenderer,
    full: WgpuRenderer,
}

fn pair() -> Option<Pair> {
    if !crate::support::gpu_adapter_available() {
        return None;
    }
    let ctx = crate::support::test_gpu_context()?;
    let reuse = WgpuRenderer::new_with_context_and_tuning(store(), ctx.clone(), tuning(true)).ok()?;
    let full = WgpuRenderer::new_with_context_and_tuning(store(), ctx.clone(), tuning(false)).ok()?;
    Some(Pair { ctx, reuse, full })
}

fn screen(pair: &Pair, renderer: &WgpuRenderer) -> Vec<u8> {
    let (_, w, h, texture) = renderer.screen_target().unwrap();
    dump_texture(&pair.ctx, texture, w, h).unwrap()
}

fn render_both(pair: &mut Pair, frame: &CompositorFrame) -> (Vec<u8>, u64, u64) {
    let reuse_out = pair.reuse.render_frame_streaming(frame).unwrap();
    let full_out = pair.full.render_frame_streaming(frame).unwrap();
    (
        screen(pair, &pair.reuse),
        reuse_out.stats.draw_calls,
        full_out.stats.draw_calls,
    )
}

fn reinsert(renderer: &mut WgpuRenderer, key: &[u8], rgba: [u8; 4]) {
    renderer.textures_mut().insert_rgba(key, WIDTH, HEIGHT, solid(rgba));
}

#[test]
fn screen_prefix_reuse_skips_unchanged_layers_and_matches_full_redraw() {
    let Some(mut pair) = pair() else {
        return;
    };

    let base = [layer("bg", b"bg", 256), layer("fg", b"fg", 256)];
    let (pixels, reuse_draws, full_draws) = render_both(&mut pair, &frame(1, &base));
    assert_eq!(reuse_draws, full_draws, "the first frame has no prefix to reuse");
    assert_eq!(pixels, solid([30, 220, 90, 255]));

    let mut with_top = base.to_vec();
    with_top.push(layer("top", b"top", 256));
    let (pixels, reuse_draws, full_draws) = render_both(&mut pair, &frame(2, &with_top));
    assert_eq!(reuse_draws, 1, "only the appended top layer is drawn");
    assert_eq!(full_draws, 3);
    assert_eq!(pixels, screen(&pair, &pair.full), "prefix reuse matches a full redraw");
    assert_eq!(pixels, solid([20, 30, 240, 255]));

    let dimmed = [
        layer("bg", b"bg", 256),
        layer("fg", b"fg", 128),
        layer("top", b"top", 256),
    ];
    let (pixels, reuse_draws, full_draws) = render_both(&mut pair, &frame(3, &dimmed));
    assert_eq!(
        reuse_draws, full_draws,
        "a changed layer below unchanged ones forces a full redraw of the screen"
    );
    assert_eq!(pixels, screen(&pair, &pair.full));

    reinsert(&mut pair.reuse, b"bg", [240, 10, 10, 255]);
    reinsert(&mut pair.full, b"bg", [240, 10, 10, 255]);
    let top_hidden = [
        layer("bg", b"bg", 256),
        layer("fg", b"fg", 256),
        layer("top", b"top", 0),
    ];
    let (pixels, reuse_draws, full_draws) = render_both(&mut pair, &frame(4, &top_hidden));
    assert_eq!(
        reuse_draws, full_draws,
        "overwritten asset content invalidates the prefix"
    );
    assert_eq!(pixels, screen(&pair, &pair.full));
    assert_eq!(pixels, solid([30, 220, 90, 255]));

    let (pixels, reuse_draws, full_draws) = render_both(&mut pair, &frame(5, &top_hidden));
    assert_eq!(reuse_draws, 0, "an identical frame needs no screen draws");
    assert_eq!(full_draws, 3);
    assert_eq!(pixels, screen(&pair, &pair.full));
}

#[test]
fn screen_prefix_reuse_drops_trailing_layers_the_previous_frame_drew() {
    let Some(mut pair) = pair() else {
        return;
    };

    let bg = layer("bg", b"bg", 256);
    let fg = layer("fg", b"fg", 256);
    let (_, _, _) = render_both(&mut pair, &frame(1, &[bg.clone(), fg]));

    let (pixels, _, _) = render_both(&mut pair, &frame(2, &[bg]));
    assert_eq!(
        pixels,
        screen(&pair, &pair.full),
        "a trailing layer removed from the frame must disappear"
    );
    assert_eq!(pixels, solid([200, 40, 60, 255]));
}

#[test]
fn screen_prefix_reuse_does_not_blend_changed_layers_with_stale_pixels() {
    let Some(mut pair) = pair() else {
        return;
    };

    let bg = layer("bg", b"bg", 256);
    let fg = layer("fg", b"fg", 256);
    let (_, _, _) = render_both(&mut pair, &frame(1, &[bg.clone(), fg]));

    let dimmed = layer("fg", b"fg", 128);
    let (pixels, _, _) = render_both(&mut pair, &frame(2, &[bg, dimmed]));
    assert_eq!(
        pixels,
        screen(&pair, &pair.full),
        "a changed trailing layer must blend with the layers below it, not with its previous pixels"
    );
}
