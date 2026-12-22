#![cfg(all(feature = "backend-wgpu", feature = "backend-soft"))]

use std::sync::Arc;

use yu_format::Codec;
use yu_gfx::ImageAction;
use yu_gfx::Viewport;
use yu_gfx::layer::EngineValue;
use yu_gfx::layer::SizeU32;
use yu_gfx::layer::TextureRef;
use yu_gfx::op::ImageOpInput;
use yu_gfx::state::GfxState;
use yu_gfx::state::config::GfxConfig;
use yu_gfx::table::ParamTable;
use yu_model::tables::YscmTable;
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

fn empty_state(w: u32, h: u32) -> GfxState {
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: Vec::new(),
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    GfxState::new(table, GfxConfig::new(Viewport::new(w, h)))
}

fn make_store(png: &[u8]) -> (TextureStore, Arc<[u8]>) {
    let key: Arc<[u8]> = Arc::from(&b"filter_src.png"[..]);
    let mut source = MemSource::new(Codec::Cp932);
    source.insert(&key[..], png.to_vec()).unwrap();
    let mut store = TextureStore::new(Box::new(source), Codec::Cp932, vec![yu_gfx::ImageFormat::Png]);
    store.resolve(&key).unwrap();
    (store, key)
}

fn call_filter(
    state: &mut GfxState,
    source: &str,
    target: Option<&str>,
    action: ImageAction,
    set: Option<i64>,
    set2: Option<i64>,
    region: Option<(i64, i64, i64, i64)>,
) {
    let op_name: &'static str = match &action {
        ImageAction::Other("saido") => "SAIDO",
        ImageAction::Other("meido") => "MEIDO",
        ImageAction::Other("sepia") => "SEPIA",
        ImageAction::Other("akarusa") => "AKARUSA",
        ImageAction::Other("mono") => "MONO",
        ImageAction::Other("mosaic") => "MOSAIC",
        ImageAction::Other("raster") => "RASTER",
        ImageAction::Other("raster2") => "RASTER2",
        ImageAction::Other("raster3") => "RASTER3",
        ImageAction::Other("blur") => "BLUR",
        ImageAction::Other("blur2") => "BLUR2",
        ImageAction::Other("blur3") => "BLUR3",
        ImageAction::Other("blur4") => "BLUR4",
        ImageAction::Trim => "TRIM",
        ImageAction::Horizontal => "HORIZONTAL",
        ImageAction::Vertical => "VERTICAL",
        ImageAction::Reverse => "REVERSE",
        ImageAction::RectPaint2 => "RECTPAINT2",
        _ => "CGACT",
    };
    state.cgact_image(ImageOpInput {
        name: op_name,
        action,
        source: yu_gfx::layer::LayerId::new(format!(":/W0/{source}").into_bytes()),
        target: target.map(|t| yu_gfx::layer::LayerId::new(format!(":/W0/{t}").into_bytes())),
        set: set.map(EngineValue::Int),
        set2: set2.map(EngineValue::Int),
        set_str: None,
        sx: None,
        sy: None,
        x: region.map(|r| r.0 as f64),
        y: region.map(|r| r.1 as f64),
        x2: region.map(|r| r.2 as f64),
        y2: region.map(|r| r.3 as f64),
        region_from_fixed: false,
    });
}

#[test]
fn wgpu_cgact_filters_match_soft_on_full_frame() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let (w, h) = (17u32, 13u32);
    let rgba: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            let x = i % w;
            let y = i / w;
            [
                ((x * 29 + y * 11 + 37) & 255) as u8,
                ((x * 7 + y * 41 + 53) & 255) as u8,
                ((x * 19 + y * 23 + 101) & 255) as u8,
                if (x + y) % 3 == 0 {
                    ((x * 31 + y * 17) & 255) as u8
                } else {
                    255
                },
            ]
        })
        .collect();
    let png = encode_png(w, h, &rgba);

    type FilterCase = (
        &'static str,
        ImageAction,
        Option<i64>,
        Option<i64>,
        Option<(i64, i64, i64, i64)>,
    );
    let cases: Vec<FilterCase> = vec![
        ("saido", ImageAction::Other("saido"), Some(64), None, None),
        ("saido_over", ImageAction::Other("saido"), Some(200), None, None),
        ("akarusa", ImageAction::Other("akarusa"), Some(160), None, None),
        ("mono", ImageAction::Other("mono"), Some(128), None, None),
        ("mosaic", ImageAction::Other("mosaic"), Some(4), None, None),
        ("mosaic3", ImageAction::Other("mosaic"), Some(3), None, None),
        ("sepia", ImageAction::Other("sepia"), None, None, None),
        ("raster", ImageAction::Other("raster"), Some(3), Some(5), None),
        ("raster2", ImageAction::Other("raster2"), Some(3), Some(7), None),
        ("raster3", ImageAction::Other("raster3"), Some(3), Some(11), None),
        ("blur_f0", ImageAction::Other("blur"), Some(2), None, None),
        ("blur2_f0", ImageAction::Other("blur2"), Some(2), None, None),
        ("blur3_f0", ImageAction::Other("blur3"), Some(2), None, None),
        ("blur4_f0", ImageAction::Other("blur4"), Some(2), None, None),
        ("trim", ImageAction::Trim, Some(15), None, None),
        ("meido", ImageAction::Other("meido"), Some(0x4080c0), None, None),
        ("horizontal_id2", ImageAction::Horizontal, None, None, None),
        ("vertical_id2", ImageAction::Vertical, None, None, None),
        ("reverse_id2", ImageAction::Reverse, None, None, None),
        (
            "meido_sub_id2",
            ImageAction::Other("meido"),
            Some(0x204060),
            None,
            Some((2, 3, 9, 10)),
        ),
        (
            "sepia_sub_id2",
            ImageAction::Other("sepia"),
            None,
            None,
            Some((2, 3, 9, 10)),
        ),
        (
            "mosaic_sub",
            ImageAction::Other("mosaic"),
            Some(2),
            None,
            Some((2, 3, 9, 10)),
        ),
        (
            "rectpaint2_sub",
            ImageAction::RectPaint2,
            Some(0x80),
            None,
            Some((1, 2, 7, 8)),
        ),
    ];

    for flag7e in [false, true] {
        for (label, action, set, set2, region) in &cases {
            let use_id2 = label.ends_with("id2") || label.contains("_id2");
            let store_s = make_store(&png).0;
            let store_w = make_store(&png).0;

            let build_state = |key: &Arc<[u8]>| {
                let mut state = empty_state(w, h);
                let a = yu_gfx::layer::LayerId::new(b":/W0/A");
                state.create_image(
                    &a,
                    TextureRef::Asset(key.clone()),
                    Some(SizeU32 { width: w, height: h }),
                );
                {
                    let node = state.nodes.get_mut(&a).unwrap();
                    let l = std::rc::Rc::make_mut(&mut node.layer);
                    l.z = 1;
                    l.alpha_aware = flag7e;
                }
                if use_id2 {
                    let b = yu_gfx::layer::LayerId::new(b":/W0/B");
                    state.create_image(
                        &b,
                        TextureRef::Asset(key.clone()),
                        Some(SizeU32 { width: w, height: h }),
                    );
                    let node = state.nodes.get_mut(&b).unwrap();
                    let l = std::rc::Rc::make_mut(&mut node.layer);
                    l.z = 5;
                    l.alpha_aware = !flag7e;
                    l.transform.x = 5.0;
                    l.transform.y = 3.0;
                }
                state
            };

            let mut st_s = build_state(&Arc::from(&b"filter_src.png"[..]));
            let mut st_w = build_state(&Arc::from(&b"filter_src.png"[..]));
            let target_name = if use_id2 { Some("B") } else { Some("A") };
            call_filter(&mut st_s, "A", target_name, action.clone(), *set, *set2, *region);
            call_filter(&mut st_w, "A", target_name, action.clone(), *set, *set2, *region);
            assert_eq!(
                st_s.image_log.len(),
                st_w.image_log.len(),
                "{label}: same frame op log expected"
            );
            let frame_s = st_s.frame();
            let frame_w = st_w.frame();

            let soft_out = SoftRenderer::new(store_s).render_frame(&frame_s);
            let ctx = yu_render::wgpu::test_gpu_context().expect("gpu adapter");
            let mut wgpu_r = yu_render::wgpu::WgpuRenderer::new_with_context(store_w, ctx).unwrap();
            let gpu_out = wgpu_r.render_frame(&frame_w).expect("wgpu render frame");

            assert_eq!(
                soft_out.surface.rgba, gpu_out.surface.rgba,
                "soft vs wgpu mismatch for {label} flag7e={flag7e}"
            );
        }
    }
}

#[test]
fn wgpu_wide_rows_and_pixel_alpha_carry_match_soft() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let (w, h) = (1100u32, 6u32);
    let src_rgba: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            let x = i % w;
            let y = i / w;
            [
                ((x * 13 + y * 29) & 255) as u8,
                ((x * 31 + y * 7) & 255) as u8,
                ((x * 3 + y * 53) & 255) as u8,
                ((x * 17 + y * 37) & 255) as u8,
            ]
        })
        .collect();
    let dst_rgba: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            let x = i % w;
            [
                ((x * 7 + 19) & 255) as u8,
                ((x * 11 + 23) & 255) as u8,
                ((x * 17 + 31) & 255) as u8,
                255u8,
            ]
        })
        .collect();

    let build = || {
        let mut state = empty_state(w, h);
        for (name, key, z) in [
            (b"A" as &[u8], b"src.png" as &[u8], 2),
            (b"B" as &[u8], b"dst.png" as &[u8], 1),
        ] {
            let id = yu_gfx::layer::LayerId::new([b":/W0/".as_slice(), name].concat());
            state.create_image(
                &id,
                TextureRef::Asset(Arc::from(key)),
                Some(SizeU32 { width: w, height: h }),
            );
            let l = std::rc::Rc::make_mut(&mut state.nodes.get_mut(&id).unwrap().layer);
            l.z = z;
            l.alpha = 256;
            l.alpha_aware = true;
        }
        state
    };

    let ctx = yu_render::wgpu::test_gpu_context().expect("gpu adapter");
    for &mode in &[
        yu_gfx::BlendMode::Normal,
        yu_gfx::BlendMode::Add,
        yu_gfx::BlendMode::Multiply,
        yu_gfx::BlendMode::PinLight,
        yu_gfx::BlendMode::Screen,
    ] {
        let mut st_s = build();
        let mut st_w = build();
        for st in [&mut st_s, &mut st_w] {
            let a = yu_gfx::layer::LayerId::new(b":/W0/A");
            let l = std::rc::Rc::make_mut(&mut st.nodes.get_mut(&a).unwrap().layer);
            l.blend = mode;
            l.alpha = 256;
            l.alpha_aware = true;
        }
        let soft =
            SoftRenderer::new(clone_store(b"src.png", b"dst.png", &src_rgba, &dst_rgba)).render_frame(&st_s.frame());
        let mut wr = yu_render::wgpu::WgpuRenderer::new_with_context(
            clone_store(b"src.png", b"dst.png", &src_rgba, &dst_rgba),
            ctx.clone(),
        )
        .unwrap();
        let gpu = wr.render_frame(&st_w.frame()).unwrap();
        assert_eq!(
            soft.surface.rgba, gpu.surface.rgba,
            "wide row mismatch for mode {mode:?}"
        );
    }
}

fn clone_store(f1: &[u8], f2: &[u8], p1: &[u8], p2: &[u8]) -> TextureStore {
    let mut source = MemSource::new(Codec::Cp932);
    source.insert(f1, encode_png(1100, 6, p1)).unwrap();
    source.insert(f2, encode_png(1100, 6, p2)).unwrap();
    let mut store = TextureStore::new(Box::new(source), Codec::Cp932, vec![yu_gfx::ImageFormat::Png]);
    store.resolve(f1).unwrap();
    store.resolve(f2).unwrap();
    store
}

struct ScaleCase {
    label: &'static str,
    action: ImageAction,
    size: (f64, f64),
    region: (f64, f64, f64, f64),
    fixed: bool,
}

#[test]
fn wgpu_size_scale_chain_matches_soft() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let (sw, sh) = (320u32, 256u32);
    let rgba: Vec<u8> = (0..usize::try_from(sw * sh).unwrap_or(0))
        .flat_map(|i| {
            let x = i % sw as usize;
            let y = i / sw as usize;
            [
                ((x * 37 + y * 11) % 251) as u8,
                ((x * 17 + y * 43) % 255) as u8,
                ((x * 59 + y * 23) % 255) as u8,
                if (x + y) % 5 == 0 { 0u8 } else { 255u8 },
            ]
        })
        .collect();
    let png = encode_png(sw, sh, &rgba);
    let key: Arc<[u8]> = Arc::from(&b"scale_chain_src.png"[..]);
    let ctx = yu_render::wgpu::test_gpu_context().unwrap();

    let cases = [
        ScaleCase {
            label: "size_region",
            action: ImageAction::SizeNearest,
            size: (200.0, 180.0),
            region: (12.0, 30.0, 211.0, 209.0),
            fixed: false,
        },
        ScaleCase {
            label: "size_full_nonint",
            action: ImageAction::SizeNearest,
            size: (275.4, 212.3),
            region: (0.0, 0.0, 319.0, 255.0),
            fixed: false,
        },
        ScaleCase {
            label: "size2_fixed",
            action: ImageAction::SizeBilinear,
            size: (190.5, 180.0),
            region: (-0.87, 30.1, 189.13, 210.5),
            fixed: true,
        },
        ScaleCase {
            label: "size2_region",
            action: ImageAction::SizeBilinear,
            size: (210.0, 200.0),
            region: (5.0, 20.0, 205.0, 180.0),
            fixed: false,
        },
    ];
    for case in cases {
        let (sx, sy) = case.size;
        let (x, y, x2, y2) = case.region;
        let mut st = empty_state(sx.round() as u32, sy.round() as u32);
        let src = yu_gfx::layer::LayerId::new(b":/W0/BUF");
        let dst = yu_gfx::layer::LayerId::new(b":/W0/SPL");
        st.create_image(
            &src,
            TextureRef::Asset(key.clone()),
            Some(SizeU32 { width: sw, height: sh }),
        );
        st.create_image(
            &dst,
            TextureRef::SolidBlack1x1,
            Some(SizeU32 {
                width: sx.round() as u32,
                height: sy.round() as u32,
            }),
        );
        st.cgact_image(ImageOpInput {
            name: "SIZE",
            action: case.action,
            source: src,
            target: Some(dst.clone()),
            set: None,
            set2: None,
            set_str: None,
            sx: Some(sx),
            sy: Some(sy),
            x: Some(x),
            y: Some(y),
            x2: Some(x2),
            y2: Some(y2),
            region_from_fixed: case.fixed,
        });
        if let Some(node) = st.nodes.get_mut(&dst) {
            let l = std::rc::Rc::make_mut(&mut node.layer);
            l.z = 1;
            l.alpha = 96;
            l.alpha_aware = true;
        }
        let frame = st.frame();
        let mut soft_r = SoftRenderer::new(make_store(&png).0);
        let mut wgpu_r = yu_render::wgpu::WgpuRenderer::new_with_context(make_store(&png).0, ctx.clone()).unwrap();
        let s = soft_r.render_frame(&frame).surface;
        let g = wgpu_r.render_frame(&frame).unwrap().surface;
        let diff = s
            .rgba
            .chunks_exact(4)
            .zip(g.rgba.chunks_exact(4))
            .filter(|(a, b)| a[..3] != b[..3])
            .count();
        assert_eq!(diff, 0, "case {} soft vs wgpu diff_px={diff}", case.label);
    }
}

#[test]
fn wgpu_persistent_layer_alpha_changes_match_soft() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let (w, h) = (128u32, 128u32);
    let rgba: Vec<u8> = (0..usize::try_from(w * h).unwrap_or(0))
        .flat_map(|i| {
            let x = i % w as usize;
            let y = i / w as usize;
            [
                ((x * 31 + y * 7) & 255) as u8,
                ((x * 11 + y * 23) & 255) as u8,
                ((x * 53 + y * 3) & 255) as u8,
                if (x + y) % 7 == 0 { 0 } else { 255 },
            ]
        })
        .collect();
    let png = encode_png(w, h, &rgba);
    let key: Arc<[u8]> = Arc::from(&b"persist_src.png"[..]);
    let ctx = yu_render::wgpu::test_gpu_context().unwrap();

    for cross_target in [false, true] {
        let mut st = empty_state(1024, 768);
        let target = if cross_target {
            yu_gfx::layer::LayerId::new(b":/W0/DST")
        } else {
            yu_gfx::layer::LayerId::new(b":/W0/A")
        };
        if cross_target {
            let src = yu_gfx::layer::LayerId::new(b":/W0/BUF");
            st.create_image(
                &src,
                TextureRef::Asset(key.clone()),
                Some(SizeU32 { width: w, height: h }),
            );
            st.create_image(
                &target,
                TextureRef::SolidBlack1x1,
                Some(SizeU32 {
                    width: 1025,
                    height: 769,
                }),
            );
            st.cgact_image(ImageOpInput {
                name: "SIZE",
                action: ImageAction::SizeNearest,
                source: src,
                target: Some(target.clone()),
                set: None,
                set2: None,
                set_str: None,
                sx: Some(1024.36),
                sy: Some(764.52),
                x: Some(0.0),
                y: Some(0.0),
                x2: Some(1023.36),
                y2: Some(763.52),
                region_from_fixed: false,
            });
        } else {
            st.create_image(
                &target,
                TextureRef::Asset(key.clone()),
                Some(SizeU32 { width: w, height: h }),
            );
            st.cgact_image(ImageOpInput {
                name: "SIZE",
                action: ImageAction::SizeNearest,
                source: target.clone(),
                target: Some(target.clone()),
                set: None,
                set2: None,
                set_str: None,
                sx: Some(129.36),
                sy: Some(100.52),
                x: Some(0.0),
                y: Some(0.0),
                x2: Some(127.0),
                y2: Some(127.0),
                region_from_fixed: false,
            });
        }

        let mut soft_r = SoftRenderer::new(make_store(&png).0);
        let mut wgpu_r = yu_render::wgpu::WgpuRenderer::new_with_context(make_store(&png).0, ctx.clone()).unwrap();
        for alpha in [16i16, 32, 64, 128, 256] {
            let mut frame = st.frame();
            for pass in &mut frame.passes {
                for op in &mut pass.ops {
                    if let yu_gfx::Op::Layer(l) = op
                        && l.id == target
                    {
                        std::rc::Rc::make_mut(l).alpha = alpha;
                    }
                }
            }
            for l in &mut frame.layers {
                if l.id == target {
                    std::rc::Rc::make_mut(l).alpha = alpha;
                }
            }
            let s = soft_r.render_frame(&frame).surface;
            let g = wgpu_r.render_frame(&frame).unwrap().surface;
            let diff = s
                .rgba
                .chunks_exact(4)
                .zip(g.rgba.chunks_exact(4))
                .filter(|(a, b)| a[..3] != b[..3])
                .count();
            assert_eq!(diff, 0, "cross_target={cross_target} alpha={alpha} diff={diff}");
        }
    }
}
