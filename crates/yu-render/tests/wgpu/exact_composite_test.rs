#![cfg(all(feature = "backend-wgpu", feature = "backend-soft"))]

use std::rc::Rc;
use std::sync::Arc;

use yu_gfx::BlendMode;
use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::MaskTransform;
use yu_gfx::Op;
use yu_gfx::Pass;
use yu_gfx::PassTarget;
use yu_gfx::TransitionDraw;
use yu_gfx::Viewport;
use yu_gfx::layer::TextureRef;
use yu_render::core::TextureStore;
use yu_render::soft::render::SoftRenderer;
use yu_vfs::MemSource;

fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut png = Vec::new();
    let mut encoder = rusty_png::Encoder::new(&mut png, width, height);
    encoder.set_color(rusty_png::ColorType::Rgba);
    encoder.set_depth(rusty_png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(rgba).unwrap();
    writer.finish().unwrap();
    png
}

fn lcg(state: &mut u32) -> u32 {
    *state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*state >> 8) & 0xffff
}

#[test]
fn wgpu_exact_compositor_matches_soft_composited_frames() {
    if !crate::support::gpu_adapter_available() {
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
    let mask_bytes: Vec<u8> = (0..w * h)
        .flat_map(|_| {
            [
                (lcg(&mut rng) % 256) as u8,
                (lcg(&mut rng) % 256) as u8,
                (lcg(&mut rng) % 256) as u8,
                255u8,
            ]
        })
        .collect();

    let bg_key: Arc<[u8]> = Arc::from(&b"exact_bg.png"[..]);
    let src_key: Arc<[u8]> = Arc::from(&b"exact_src.png"[..]);
    let mask_key: Arc<[u8]> = Arc::from(&b"exact_mask.png"[..]);

    let modes = BlendMode::ALL;
    let mut cases = Vec::new();
    for &mode in &modes {
        for layer_a in [1i16, 64, 128, 200, 255, 256] {
            for pixel_alpha in [false, true] {
                cases.push((mode, layer_a, pixel_alpha));
            }
        }
    }

    let mut checked = 0usize;
    for (idx, &(mode, layer_a, pixel_alpha)) in cases.iter().enumerate() {
        let mut frame = CompositorFrame::new(1, Viewport::new(w, h));
        frame.clear = Clear::explicit([0, 0, 0, 255]);
        frame.filter.min = yu_gfx::FilterMode::Point;
        frame.filter.mag = yu_gfx::FilterMode::Point;

        let bg_layer = Rc::new(Layer {
            id: LayerId::new(format!("bg-{idx}")),
            seq: 0,
            z: 0,
            alpha: 256,
            blend: BlendMode::Normal,
            visible: true,
            texture: TextureRef::Asset(bg_key.clone()),
            alpha_aware: true,
            ..Layer::default()
        });
        let src_layer = Rc::new(Layer {
            id: LayerId::new(format!("src-{idx}")),
            seq: 1,
            z: 1,
            alpha: layer_a,
            blend: mode,
            visible: true,
            texture: TextureRef::Asset(src_key.clone()),
            alpha_aware: pixel_alpha,
            transform: yu_gfx::Transform {
                x: 3.0,
                y: 2.0,
                ..Default::default()
            },
            ..Layer::default()
        });
        let mask_layer = Rc::new(Layer {
            id: LayerId::new(format!("mask-{idx}")),
            texture: TextureRef::Asset(mask_key.clone()),
            ..Layer::default()
        });

        let mut ops = vec![Op::Layer(bg_layer.clone()), Op::Layer(src_layer.clone())];
        // Also exercise masked transition on roughly a third of cases with varied t/ta/slot
        if idx % 3 == 0 {
            let t = match idx % 5 {
                0 => 32i16,
                1 => 128,
                2 => 255,
                3 => 200,
                _ => 17,
            };
            let ta = match idx % 4 {
                0 => 65i16,
                1 => 256,
                2 => 0,
                _ => 127,
            };
            let mut tl = (*src_layer).clone();
            tl.alpha = 0x100 | (layer_a & 0xff);
            let tl = Rc::new(tl);
            ops.push(Op::Transition(TransitionDraw {
                layer: tl,
                from: TextureRef::Asset(src_key.clone()),
                to: Some(TextureRef::Asset(mask_key.clone())),
                to_base: None,
                fade: 0.0,
                t,
                ta,
                tid: Some(mask_layer.id.clone()),
                from_layer: None,
                to_layer: None,
                mask_transform: MaskTransform {
                    reverse: idx % 2 == 0,
                    flip_h: false,
                    flip_v: false,
                },
            }));
        }
        frame.passes.push(Pass {
            target: PassTarget::Screen,
            ops,
            clear: Some(Clear::explicit([0, 0, 0, 255])),
        });
        frame.layers = vec![bg_layer, src_layer];

        // merge src and mask assets into both stores via combined MemSource:
        let make_full_store = || {
            let mut source = MemSource::new();
            source.insert(&bg_key[..], encode_png(w, h, &base)).unwrap();
            source.insert(&src_key[..], encode_png(w, h, &src_bytes)).unwrap();
            source.insert(&mask_key[..], encode_png(w, h, &mask_bytes)).unwrap();
            let mut store = TextureStore::new(Box::new(source), vec![yu_gfx::ImageFormat::Png]);
            store.resolve(&bg_key).unwrap();
            store.resolve(&src_key).unwrap();
            store.resolve(&mask_key).unwrap();
            store
        };
        let store_s = make_full_store();
        let store_w = make_full_store();

        let soft_out = SoftRenderer::new(store_s).render_frame(&frame);
        let ctx = crate::support::test_gpu_context().expect("gpu adapter");
        let mut wgpu_r = yu_render::wgpu::WgpuRenderer::new_with_context(store_w, ctx).unwrap();
        let gpu_out = wgpu_r.render_frame(&frame).expect("wgpu render frame");

        assert_eq!(soft_out.surface.rgba.len(), gpu_out.surface.rgba.len());
        for (pixel, (cpu, gpu)) in soft_out
            .surface
            .rgba
            .chunks_exact(4)
            .zip(gpu_out.surface.rgba.chunks_exact(4))
            .enumerate()
        {
            assert_eq!(
                cpu,
                gpu,
                "case {idx}: mode={mode:?} A={layer_a} pa={pixel_alpha} x={} y={}",
                pixel % w as usize,
                pixel / w as usize
            );
        }
        checked += 1;
    }
    assert_eq!(checked, cases.len());
}

#[test]
fn wgpu_exact_compositor_matches_soft_on_carry_and_subpixel_stress() {
    if !crate::support::gpu_adapter_available() {
        return;
    }
    let (w, h) = (137u32, 121u32);
    let mut rng = 0x8765_4321u32;
    let make_rgba = |rng: &mut u32, opaque: bool| -> Vec<u8> {
        (0..w * h)
            .flat_map(|_| {
                [
                    (lcg(rng) % 256) as u8,
                    (lcg(rng) % 256) as u8,
                    (lcg(rng) % 256) as u8,
                    if opaque { 255 } else { (lcg(rng) % 256) as u8 },
                ]
            })
            .collect()
    };
    let bg = make_rgba(&mut rng, true);
    let src = make_rgba(&mut rng, true);
    let src_alpha = make_rgba(&mut rng, false);
    let mask = make_rgba(&mut rng, true);

    let make_full_store = || {
        let mut source = MemSource::new();
        source.insert(&b"sb.png"[..], encode_png(w, h, &bg)).unwrap();
        source.insert(&b"ss.png"[..], encode_png(w, h, &src)).unwrap();
        source.insert(&b"ssa.png"[..], encode_png(w, h, &src_alpha)).unwrap();
        source.insert(&b"sm.png"[..], encode_png(w, h, &mask)).unwrap();
        let mut store = TextureStore::new(Box::new(source), vec![yu_gfx::ImageFormat::Png]);
        for k in [&b"sb.png"[..], &b"ss.png"[..], &b"ssa.png"[..], &b"sm.png"[..]] {
            store.resolve(&Arc::from(k)).unwrap();
        }
        store
    };

    let bg_key: Arc<[u8]> = Arc::from(&b"sb.png"[..]);
    let src_key: Arc<[u8]> = Arc::from(&b"ss.png"[..]);
    let sa_key: Arc<[u8]> = Arc::from(&b"ssa.png"[..]);
    let mask_key: Arc<[u8]> = Arc::from(&b"sm.png"[..]);

    let mut checked = 0usize;
    for scenario in 0..48usize {
        let mut frame = CompositorFrame::new(1, Viewport::new(w, h));
        frame.clear = Clear::default_black();
        frame.filter.min = yu_gfx::FilterMode::Point;
        frame.filter.mag = yu_gfx::FilterMode::Point;

        let bg_layer = Rc::new(Layer {
            id: LayerId::new(format!("sbg-{scenario}")),
            alpha: 256,
            blend: BlendMode::Normal,
            visible: true,
            texture: TextureRef::Asset(bg_key.clone()),
            alpha_aware: true,
            ..Layer::default()
        });
        let mut ops = vec![Op::Layer(bg_layer.clone())];
        let layers = vec![bg_layer];

        // Stack 12 full-bleed carry-eligible draws so cross-row mm3 chains span 12 * 117 rows.
        for stack in 0..12u32 {
            let is_px = scenario % 2 == 0;
            let (layer_a, tex) = if scenario < 16 {
                (
                    256i16,
                    TextureRef::Asset(if is_px { sa_key.clone() } else { src_key.clone() }),
                )
            } else if scenario < 32 {
                let a = 0x0100i16 | (scenario as i16 & 0x3f);
                (a, TextureRef::Asset(sa_key.clone()))
            } else {
                (64i16 + (scenario as i16 % 192), TextureRef::Asset(sa_key.clone()))
            };
            let use_mask = scenario >= 32;
            if use_mask {
                let t = 20i16 + ((scenario * 7 + stack as usize * 3) % 235) as i16;
                let ta = [0i16, 65, 128, 200, 255, 511, 1023][(scenario + stack as usize) % 7];
                let layer = Rc::new(Layer {
                    id: LayerId::new(format!("mstack-{scenario}-{stack}")),
                    alpha: layer_a,
                    blend: BlendMode::Normal,
                    visible: true,
                    texture: tex.clone(),
                    alpha_aware: false,
                    transform: yu_gfx::Transform {
                        x: 1.0,
                        y: 3.0,
                        ..Default::default()
                    },
                    ..Layer::default()
                });
                ops.push(Op::Transition(TransitionDraw {
                    layer,
                    from: tex,
                    to: Some(TextureRef::Asset(mask_key.clone())),
                    to_base: None,
                    fade: 0.0,
                    t,
                    ta,
                    tid: None,
                    from_layer: None,
                    to_layer: None,
                    mask_transform: MaskTransform {
                        reverse: stack % 2 == 1,
                        flip_h: stack % 3 == 0,
                        flip_v: false,
                    },
                }));
            } else {
                let layer = Rc::new(Layer {
                    id: LayerId::new(format!("stack-{scenario}-{stack}")),
                    alpha: layer_a,
                    blend: BlendMode::Normal,
                    visible: true,
                    texture: tex,
                    alpha_aware: is_px,
                    transform: yu_gfx::Transform {
                        x: if scenario % 4 == 0 { 2.0 } else { 1.5 },
                        y: 3.0,
                        ..Default::default()
                    },
                    ..Layer::default()
                });
                ops.push(Op::Layer(layer));
            }
        }
        frame.passes.push(Pass {
            target: PassTarget::Screen,
            ops,
            clear: Some(Clear::default_black()),
        });
        frame.layers = layers;

        let soft_out = SoftRenderer::new(make_full_store()).render_frame(&frame);
        let ctx = crate::support::test_gpu_context().expect("gpu adapter");
        let mut wgpu_r = yu_render::wgpu::WgpuRenderer::new_with_context(make_full_store(), ctx).unwrap();
        let gpu_out = wgpu_r.render_frame(&frame).expect("wgpu render frame");

        assert_eq!(
            soft_out.surface.rgba, gpu_out.surface.rgba,
            "soft vs wgpu mismatch on carry stress scenario {scenario}"
        );
        checked += 1;
    }
    assert_eq!(checked, 48);
}

#[test]
fn wgpu_exact_compositor_matches_soft_on_overlapping_multi_pass_sequences() {
    if !crate::support::gpu_adapter_available() {
        return;
    }
    let (w, h) = (97u32, 61u32);
    let mut rng = 0x9e37_79b9u32;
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
    let keys: Vec<Arc<[u8]>> = (0..4)
        .map(|i| Arc::from(format!("seq_tex_{i}.png").into_bytes()))
        .collect();
    let make_store = || {
        let mut source = MemSource::new();
        for k in &keys {
            source.insert(&k[..], encode_png(w, h, &base)).unwrap();
        }
        let mut store = TextureStore::new(Box::new(source), vec![yu_gfx::ImageFormat::Png]);
        for k in &keys {
            store.resolve(k).unwrap();
        }
        store
    };
    let layers_for_pass = |p: usize| -> Vec<Rc<Layer>> {
        (0..10)
            .map(|k| {
                Rc::new(Layer {
                    id: LayerId::new(format!("seq-{p}-{k}")),
                    seq: (p * 32 + k) as u64,
                    z: k as i64,
                    alpha: [256, 200, 128, 64, 255, 32, 180, 220, 150, 90][k],
                    blend: [BlendMode::Normal, BlendMode::Multiply, BlendMode::Screen][(p + k) % 3],
                    visible: true,
                    texture: TextureRef::Asset(keys[(p * 2 + k) % keys.len()].clone()),
                    alpha_aware: true,
                    transform: yu_gfx::Transform {
                        x: ((k * 11 + p * 7) % 60) as f64 - 12.0,
                        y: ((k * 5 + p * 13) % 44) as f64 - 9.0,
                        ..Default::default()
                    },
                    ..Layer::default()
                })
            })
            .collect()
    };

    for frame_no in 1..=10u64 {
        let mut soft = SoftRenderer::new(make_store());
        let ctx = crate::support::test_gpu_context().expect("gpu adapter");
        let mut wgpu_r = yu_render::wgpu::WgpuRenderer::new_with_context(make_store(), ctx).unwrap();
        wgpu_r.set_defer_snapshots(false);
        let mut frame = CompositorFrame::new(frame_no, Viewport::new(w, h));
        frame.clear = Clear::explicit([0, 0, 0, 255]);
        frame.filter.min = yu_gfx::FilterMode::Point;
        frame.filter.mag = yu_gfx::FilterMode::Point;
        let layers = layers_for_pass(frame_no as usize);
        frame.passes.push(Pass {
            target: PassTarget::Screen,
            ops: layers.iter().map(|l| Op::Layer(l.clone())).collect(),
            clear: None,
        });
        frame.passes.push(Pass {
            target: PassTarget::Screen,
            ops: layers.iter().rev().take(4).map(|l| Op::Layer(l.clone())).collect(),
            clear: None,
        });
        frame.layers = layers;
        let expected = soft.render_frame(&frame);
        let got = wgpu_r.render_frame(&frame).expect("wgpu render");
        assert_eq!(expected.surface.rgba, got.surface.rgba, "frame {frame_no} mismatch");
    }
}
