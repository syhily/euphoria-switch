#![cfg(feature = "backend-wgpu")]

use std::rc::Rc;

use yu_gfx::BlendMode;
use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::FilterMode;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::Op;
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
use yu_test_support::soft::SoftRenderer;
use yu_vfs::MemSource;

const WIDTH: u32 = 13;
const HEIGHT: u32 = 9;
const SOURCE: &[u8] = b"present-scaled-source";
const BACKGROUND: &[u8] = b"present-scaled-background";

fn pattern(width: u32, height: u32, alpha_base: u8) -> Vec<u8> {
    (0..width * height)
        .flat_map(|i| {
            let i = i as u8;
            [
                i.wrapping_mul(7),
                255 - i.wrapping_mul(3),
                i.wrapping_mul(11),
                alpha_base.saturating_add(i % 48),
            ]
        })
        .collect()
}

fn store() -> TextureStore {
    let mut store = TextureStore::new(Box::new(MemSource::new()), vec![]);
    store.insert_rgba(SOURCE, 7, 5, pattern(7, 5, 160));
    store.insert_rgba(BACKGROUND, WIDTH, HEIGHT, pattern(WIDTH, HEIGHT, 255));
    store
}

#[derive(Clone, Copy)]
struct Placement {
    name: &'static str,

    x: f64,

    y: f64,

    scale_x: f64,

    scale_y: f64,
}

fn frame(placement: Placement, blend: BlendMode) -> CompositorFrame {
    let background = Rc::new(Layer {
        id: LayerId::new("background"),
        texture: TextureRef::Asset(BACKGROUND.to_vec().into()),
        blend: BlendMode::Normal,
        ..Layer::default()
    });
    let scaled = Rc::new(Layer {
        id: LayerId::new("scaled"),
        texture: TextureRef::Asset(SOURCE.to_vec().into()),
        blend,
        alpha: 200,
        alpha_aware: true,
        kind: LayerKind::Image {
            size: Some(SizeU32 { width: 7, height: 5 }),
        },
        transform: Transform {
            x: placement.x,
            y: placement.y,
            affine: yu_gfx::layer::Affine {
                bx: placement.scale_x * 10000.0,
                by: placement.scale_y * 10000.0,
                ..yu_gfx::layer::Affine::engine_default()
            },
        },
        ..Layer::default()
    });
    let mut frame = CompositorFrame::new(1, Viewport::new(WIDTH, HEIGHT));
    frame.clear = Clear::explicit([9, 18, 27, 255]);
    frame.filter.min = FilterMode::Linear;
    frame.filter.mag = FilterMode::Linear;
    frame.passes.push(Pass {
        target: PassTarget::Screen,
        clear: Some(Clear::explicit([9, 18, 27, 255])),
        ops: vec![Op::Layer(Rc::clone(&background)), Op::Layer(Rc::clone(&scaled))],
    });
    frame.layers = vec![background, scaled];
    frame
}

fn carry_tunings() -> [(RenderTuning, &'static str); 2] {
    [
        (RenderTuning::default(), "emulate"),
        (
            RenderTuning {
                exact_carry_relaxed: true,
                ..RenderTuning::default()
            },
            "per-pixel",
        ),
    ]
}

fn assert_frames(
    label: &str,
    placement: Placement,
    carry: &str,
    blend: BlendMode,
    ctx: &GpuContext,
    tuning: RenderTuning,
    max_delta: u8,
) {
    let frame = frame(placement, blend);
    let expected = SoftRenderer::new(store()).render_frame(&frame);
    let mut renderer = WgpuRenderer::new_with_context_and_tuning(store(), ctx.clone(), tuning).unwrap();
    let actual = renderer.render_frame(&frame).unwrap();
    assert_eq!(actual.surface.rgba.len(), expected.surface.rgba.len());
    let mut worst = 0u8;
    for (index, (cpu, gpu)) in expected
        .surface
        .rgba
        .chunks_exact(4)
        .zip(actual.surface.rgba.chunks_exact(4))
        .enumerate()
    {
        for c in 0..4 {
            let delta = cpu[c].abs_diff(gpu[c]);
            assert!(
                delta <= max_delta,
                "{label} ({carry}, {blend:?}) pixel {index} channel {c}: cpu={cpu:?} gpu={gpu:?} delta={delta} > {max_delta}"
            );
            worst = worst.max(delta);
        }
    }
    if max_delta == 0 {
        assert_eq!(worst, 0);
    }
}

#[test]
fn exact_compose_integral_scaled_linear_sampling_matches_soft_for_both_carries() {
    let Some(ctx) = crate::support::test_gpu_context() else {
        return;
    };
    for placement in [
        Placement {
            name: "2x upscale clipped on the left",
            x: -3.0,
            y: 1.0,
            scale_x: 2.0,
            scale_y: 2.0,
        },
        Placement {
            name: "3x upscale clipped on the right and bottom",
            x: 9.0,
            y: 7.0,
            scale_x: 3.0,
            scale_y: 3.0,
        },
        Placement {
            name: "negative 2x upscale flipped past the top-left corner",
            x: 6.0,
            y: 8.0,
            scale_x: -2.0,
            scale_y: -2.0,
        },
    ] {
        for (tuning, carry) in carry_tunings() {
            for blend in [BlendMode::Normal, BlendMode::Add, BlendMode::Screen] {
                assert_frames(placement.name, placement, carry, blend, &ctx, tuning, 0);
            }
        }
    }
}

#[test]
fn exact_compose_subpixel_scaled_linear_sampling_stays_within_one_step_of_soft_for_both_carries() {
    let Some(ctx) = crate::support::test_gpu_context() else {
        return;
    };
    for placement in [
        Placement {
            name: "fractional upscale",
            x: 2.0,
            y: -1.0,
            scale_x: 1.5,
            scale_y: 2.5,
        },
        Placement {
            name: "downscale clipped on the right",
            x: 9.0,
            y: 2.0,
            scale_x: 0.5,
            scale_y: 1.0,
        },
        Placement {
            name: "non-dyadic upscale at a fractional position",
            x: 2.3,
            y: 1.7,
            scale_x: 1.3,
            scale_y: 1.1,
        },
        Placement {
            name: "non-dyadic downscale",
            x: -1.25,
            y: 3.4,
            scale_x: 0.7,
            scale_y: 0.9,
        },
        Placement {
            name: "quarter upscale flipped past the left edge",
            x: 6.75,
            y: -2.5,
            scale_x: -2.25,
            scale_y: 2.25,
        },
    ] {
        for (tuning, carry) in carry_tunings() {
            for blend in [BlendMode::Normal, BlendMode::Add, BlendMode::Screen] {
                assert_frames(placement.name, placement, carry, blend, &ctx, tuning, 1);
            }
        }
    }
}

fn max_delta(a: &[u8], b: &[u8], channels: &[usize]) -> u8 {
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .map(|(p, q)| channels.iter().map(|&c| p[c].abs_diff(q[c])).max().unwrap_or(0))
        .max()
        .unwrap_or(0)
}

#[test]
fn raster_quad_layers_stay_within_two_rounding_steps_of_the_soft_reference() {
    let Some(ctx) = crate::support::test_gpu_context() else {
        return;
    };
    let frame = crate::raster_simple::frame(1);
    let expected = SoftRenderer::new(crate::raster_simple::store()).render_frame(&frame);
    let tuning = RenderTuning {
        raster_simple_layers: true,
        exact_carry_relaxed: true,
        ..RenderTuning::default()
    };
    let mut renderer =
        WgpuRenderer::new_with_context_and_tuning(crate::raster_simple::store(), GpuContext::clone(&ctx), tuning)
            .unwrap();
    let actual = renderer.render_frame(&frame).unwrap();
    assert_eq!(actual.surface.rgba.len(), expected.surface.rgba.len());
    assert!(
        max_delta(&expected.surface.rgba, &actual.surface.rgba, &[0, 1, 2]) <= 2,
        "hardware blending rounds to nearest, so four stacked layers drift by at most two RGB steps"
    );
    assert!(
        max_delta(&expected.surface.rgba, &actual.surface.rgba, &[3]) <= 1,
        "hardware blending keeps the uncovered alpha formula within one step"
    );
}
