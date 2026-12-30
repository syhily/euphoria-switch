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
use yu_gfx::layer::Transform;
use yu_render::core::RenderTuning;
use yu_render::core::TextureStore;
use yu_render::wgpu::GpuContext;
use yu_render::wgpu::WgpuRenderer;
use yu_render::wgpu::readback::dump_texture;
use yu_vfs::MemSource;

use crate::support::copy;

const WIDTH: u32 = 48;
const HEIGHT: u32 = 32;

fn store() -> TextureStore {
    let mut store = TextureStore::new(Box::new(MemSource::new()), vec![]);
    let count = (WIDTH * HEIGHT) as usize;
    let bg: Vec<u8> = (0..count)
        .flat_map(|i| {
            let x = i as u8;
            [20 + x % 7, 40 + x % 13, 90 + x % 29, 255]
        })
        .collect();
    let overlay: Vec<u8> = (0..count)
        .flat_map(|i| {
            let x = (i * 3) as u8;
            [200 - x % 11, 120 + x % 17, 30 + x % 5, 255]
        })
        .collect();
    let glass: Vec<u8> = (0..count)
        .flat_map(|i| {
            let x = i as u8;
            let alpha = if i % 5 == 0 { 0 } else { (i * 37) % 256 } as u8;
            [250 - x % 3, 60 + x % 9, 180, alpha]
        })
        .collect();
    store.insert_rgba(b"bg", WIDTH, HEIGHT, bg);
    store.insert_rgba(b"overlay", WIDTH, HEIGHT, overlay);
    store.insert_rgba(b"glass", WIDTH, HEIGHT, glass);
    store
}

fn layer(id: &str, key: &[u8], alpha: i16, alpha_aware: bool, x: f64, y: f64) -> Rc<Layer> {
    Rc::new(Layer {
        id: LayerId::new(id),
        texture: TextureRef::Asset(key.to_vec().into()),
        blend: BlendMode::Normal,
        alpha,
        alpha_aware,
        kind: LayerKind::Image {
            size: Some(SizeU32 {
                width: WIDTH,
                height: HEIGHT,
            }),
        },
        transform: Transform {
            x,
            y,
            ..Transform::default()
        },
        ..Layer::default()
    })
}

fn frame(id: u64, with_screen_copy: bool) -> CompositorFrame {
    let mut frame = CompositorFrame::new(id, Viewport::new(WIDTH, HEIGHT));
    frame.clear = Clear::explicit([5, 6, 7, 255]);
    let layers = [
        layer("bg", b"bg", 256, false, 0.0, 0.0),
        layer("overlay", b"overlay", 128, false, 3.0, 2.0),
        layer("glass", b"glass", 256, true, 0.0, 0.0),
        layer("overlay2", b"overlay", 200, false, -5.0, 7.0),
    ];
    let ops = layers.iter().cloned().map(yu_gfx::Op::Layer).collect();
    frame.passes.push(Pass {
        target: PassTarget::Screen,
        clear: Some(Clear::explicit([5, 6, 7, 255])),
        ops,
    });
    frame.layers = layers.to_vec();
    if with_screen_copy {
        frame.passes.push(copy(1));
    }
    frame
}

fn render(ctx: &GpuContext, tuning: RenderTuning, with_screen_copy: bool) -> (Vec<u8>, u64) {
    let mut renderer = WgpuRenderer::new_with_context_and_tuning(store(), ctx.clone(), tuning).unwrap();
    renderer.set_defer_snapshots(false);
    let out = renderer.render_frame_streaming(&frame(1, with_screen_copy)).unwrap();
    let (_, w, h, texture) = renderer.screen_target().unwrap();
    let pixels = dump_texture(ctx, texture, w, h).unwrap();
    (pixels, out.stats.draw_calls)
}

fn max_delta(a: &[u8], b: &[u8], channels: &[usize]) -> u8 {
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .map(|(p, q)| channels.iter().map(|&c| p[c].abs_diff(q[c])).max().unwrap_or(0))
        .max()
        .unwrap_or(0)
}

#[test]
fn raster_simple_layers_match_exact_output_within_rounding() {
    if !crate::support::gpu_adapter_available() {
        return;
    }
    let ctx = crate::support::test_gpu_context().unwrap();
    let exact = RenderTuning {
        text_gpu: false,
        ..RenderTuning::default()
    };
    let relaxed = RenderTuning {
        exact_carry_relaxed: true,
        ..exact
    };
    let raster = RenderTuning {
        raster_simple_layers: true,
        ..relaxed
    };
    let (exact_pixels, exact_draws) = render(&ctx, exact, false);
    let (relaxed_pixels, relaxed_draws) = render(&ctx, relaxed, false);
    let (raster_pixels, raster_draws) = render(&ctx, raster, false);

    assert_eq!(exact_draws, 7, "exact: 1+1+4+1 dispatches");
    assert_eq!(relaxed_draws, 4, "relaxed carry: one dispatch per layer");
    assert_eq!(raster_draws, 4, "raster: one hardware-blended draw per layer");
    assert!(max_delta(&relaxed_pixels, &exact_pixels, &[0, 1, 2, 3]) <= 1);
    assert!(
        max_delta(&raster_pixels, &exact_pixels, &[0, 1, 2]) <= 2,
        "hardware blending rounds to nearest, so four stacked layers drift by at most two steps"
    );

    let mut glass = store();
    let uncovered_alpha_delta = glass
        .resolve(b"glass")
        .unwrap()
        .rgba
        .chunks_exact(4)
        .zip(raster_pixels.chunks_exact(4))
        .zip(exact_pixels.chunks_exact(4))
        .filter(|((src, _), _)| src[3] == 0)
        .map(|((_, r), e)| r[3].abs_diff(e[3]))
        .max()
        .unwrap_or(0);
    assert!(
        uncovered_alpha_delta <= 1,
        "alpha under non-alpha-aware layers keeps the CPU formula"
    );
}

#[test]
fn raster_routing_backs_off_when_the_frame_reads_the_screen() {
    if !crate::support::gpu_adapter_available() {
        return;
    }
    let ctx = crate::support::test_gpu_context().unwrap();
    let relaxed = RenderTuning {
        text_gpu: false,
        exact_carry_relaxed: true,
        ..RenderTuning::default()
    };
    let raster = RenderTuning {
        raster_simple_layers: true,
        ..relaxed
    };
    let (relaxed_pixels, _) = render(&ctx, relaxed, true);
    let (raster_pixels, raster_draws) = render(&ctx, raster, true);
    assert_eq!(raster_pixels, relaxed_pixels, "screen reads force the exact path");
    assert_eq!(raster_draws, 4, "exact dispatch multiplicity is kept for screen reads");
}
