#![cfg(all(feature = "backend-wgpu", feature = "backend-soft"))]

use std::rc::Rc;
use std::sync::Arc;

use yu_gfx::BlendMode;
use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::Op;
use yu_gfx::Pass;
use yu_gfx::PassTarget;
use yu_gfx::Viewport;
use yu_gfx::layer::TextureRef;
use yu_render::core::RenderTuning;
use yu_render::core::TextureStore;
use yu_render::soft::render::SoftRenderer;
use yu_render::wgpu::WgpuRenderer;
use yu_vfs::MemSource;

fn encode_png(width: u32, height: u32, rgba: &[u8], with_alpha: bool) -> Vec<u8> {
    let mut png = Vec::new();
    let mut encoder = rusty_png::Encoder::new(&mut png, width, height);
    encoder.set_color(if with_alpha {
        rusty_png::ColorType::Rgba
    } else {
        rusty_png::ColorType::Rgb
    });
    encoder.set_depth(rusty_png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    if with_alpha {
        writer.write_image_data(rgba).unwrap();
    } else {
        let rgb: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        writer.write_image_data(&rgb).unwrap();
    }
    writer.finish().unwrap();
    png
}

fn lcg(state: &mut u32) -> u32 {
    *state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*state >> 8) & 0xffff
}

fn render_pair(frame: &CompositorFrame, make_store: impl Fn() -> TextureStore) -> (Vec<u8>, Vec<u8>) {
    let soft = SoftRenderer::new(make_store()).render_frame(frame);
    let ctx = yu_render::wgpu::test_gpu_context().expect("gpu adapter");
    let tuning = RenderTuning {
        exact_compute: false,
        text_gpu: false,
        pipeline_prewarm: false,
        ..Default::default()
    };
    let mut renderer = WgpuRenderer::new_with_context_and_tuning(make_store(), ctx, tuning).expect("wgpu renderer");
    let gpu = renderer.render_frame(frame).expect("quad render");
    (soft.surface.rgba.to_vec(), gpu.surface.rgba.to_vec())
}

#[test]
fn quad_subtract_white_highlight_matches_soft_row_kernel() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let (w, h) = (64u32, 32u32);
    let mut rng = 7u32;
    let bg: Vec<u8> = (0..w * h)
        .flat_map(|_| {
            [
                (lcg(&mut rng) % 256) as u8,
                (lcg(&mut rng) % 256) as u8,
                (lcg(&mut rng) % 256) as u8,
                255u8,
            ]
        })
        .collect();
    let bar: Vec<u8> = vec![255u8; (w * h * 4) as usize];
    let bg_key: Arc<[u8]> = Arc::from(&b"quad_sub_bg.png"[..]);
    let bar_key: Arc<[u8]> = Arc::from(&b"quad_sub_bar.png"[..]);

    for layer_a in [64i16, 128, 200, 256] {
        for pixel_alpha in [false, true] {
            let mut frame = CompositorFrame::new(1, Viewport::new(w, h));
            frame.clear = Clear::explicit([0, 0, 0, 255]);
            frame.filter.min = yu_gfx::FilterMode::Point;
            frame.filter.mag = yu_gfx::FilterMode::Point;
            let bg_layer = Rc::new(Layer {
                id: LayerId::new("bg"),
                alpha: 256,
                blend: BlendMode::Normal,
                visible: true,
                texture: TextureRef::Asset(bg_key.clone()),
                ..Layer::default()
            });
            let bar_layer = Rc::new(Layer {
                id: LayerId::new("bar"),
                alpha: layer_a,
                blend: BlendMode::Subtract,
                visible: true,
                texture: TextureRef::Asset(bar_key.clone()),
                alpha_aware: pixel_alpha,
                ..Layer::default()
            });
            frame.passes.push(Pass {
                target: PassTarget::Screen,
                ops: vec![Op::Layer(bg_layer.clone()), Op::Layer(bar_layer.clone())],
                clear: Some(Clear::explicit([0, 0, 0, 255])),
            });
            frame.layers = vec![bg_layer, bar_layer];
            let make_store = || {
                let mut source = MemSource::new();
                source.insert(&bg_key[..], encode_png(w, h, &bg, true)).unwrap();
                source.insert(&bar_key[..], encode_png(w, h, &bar, true)).unwrap();
                let mut store = TextureStore::new(Box::new(source), vec![yu_gfx::ImageFormat::Png]);
                store.resolve(&bg_key).unwrap();
                store.resolve(&bar_key).unwrap();
                store
            };
            let (soft, gpu) = render_pair(&frame, make_store);
            for (ps, pg) in soft.chunks_exact(4).zip(gpu.chunks_exact(4)) {
                for c in 0..3 {
                    assert!(
                        (i32::from(ps[c]) - i32::from(pg[c])).unsigned_abs() <= 2,
                        "white Subtract mismatch at a={layer_a} pa={pixel_alpha}: soft={ps:?} quad={pg:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn quad_blend_modes_match_soft_within_visible_tolerance() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let (w, h) = (97u32, 53u32);
    let mut rng = 0x1234_5678u32;
    let base: Vec<u8> = (0..w * h)
        .flat_map(|_| {
            [
                (lcg(&mut rng) % 256) as u8,
                (lcg(&mut rng) % 256) as u8,
                (lcg(&mut rng) % 256) as u8,
                255u8,
            ]
        })
        .collect();
    let src_bytes: Vec<u8> = (0..w * h)
        .flat_map(|_| {
            [
                (lcg(&mut rng) % 256) as u8,
                (lcg(&mut rng) % 256) as u8,
                (lcg(&mut rng) % 256) as u8,
                (lcg(&mut rng) % 256) as u8,
            ]
        })
        .collect();
    let bg_key: Arc<[u8]> = Arc::from(&b"quad_bg.png"[..]);
    let src_key: Arc<[u8]> = Arc::from(&b"quad_src.png"[..]);

    for (mode, max_mean_abs) in [
        (BlendMode::Normal, 1.5),
        (BlendMode::Add, 10.0),
        (BlendMode::Multiply, 1.5),
        (BlendMode::Screen, 1.5),
        (BlendMode::Exclusion, 1.5),
    ] {
        for pixel_alpha in [false, true] {
            for layer_a in [64i16, 128, 256] {
                let mut frame = CompositorFrame::new(1, Viewport::new(w, h));
                frame.clear = Clear::explicit([0, 0, 0, 255]);
                frame.filter.min = yu_gfx::FilterMode::Point;
                frame.filter.mag = yu_gfx::FilterMode::Point;
                let bg_layer = Rc::new(Layer {
                    id: LayerId::new("bg"),
                    alpha: 256,
                    blend: BlendMode::Normal,
                    visible: true,
                    texture: TextureRef::Asset(bg_key.clone()),
                    ..Layer::default()
                });
                let src_layer = Rc::new(Layer {
                    id: LayerId::new("src"),
                    alpha: layer_a,
                    blend: mode,
                    visible: true,
                    texture: TextureRef::Asset(src_key.clone()),
                    alpha_aware: pixel_alpha,
                    transform: yu_gfx::Transform {
                        x: 1.0,
                        y: 1.0,
                        ..Default::default()
                    },
                    ..Layer::default()
                });
                frame.passes.push(Pass {
                    target: PassTarget::Screen,
                    ops: vec![Op::Layer(bg_layer.clone()), Op::Layer(src_layer.clone())],
                    clear: Some(Clear::explicit([0, 0, 0, 255])),
                });
                frame.layers = vec![bg_layer, src_layer];
                let make_store = || {
                    let mut source = MemSource::new();
                    source.insert(&bg_key[..], encode_png(w, h, &base, false)).unwrap();
                    source
                        .insert(&src_key[..], encode_png(w, h, &src_bytes, pixel_alpha))
                        .unwrap();
                    let mut store = TextureStore::new(Box::new(source), vec![yu_gfx::ImageFormat::Png]);
                    store.resolve(&bg_key).unwrap();
                    store.resolve(&src_key).unwrap();
                    store
                };
                let (soft, gpu) = render_pair(&frame, make_store);
                let mut abs_sum = 0u64;
                let mut count = 0u64;
                for (ps, pg) in soft.chunks_exact(4).zip(gpu.chunks_exact(4)) {
                    for c in 0..3 {
                        abs_sum += u64::from((i32::from(ps[c]) - i32::from(pg[c])).unsigned_abs());
                        count += 1;
                    }
                }
                let mean_abs = abs_sum as f64 / count as f64;
                assert!(
                    mean_abs <= max_mean_abs,
                    "{mode:?} pa={pixel_alpha} a={layer_a} mean_abs={mean_abs:.2} exceeds {max_mean_abs}"
                );
            }
        }
    }
}
