use std::rc::Rc;

use yu_gfx::frame::TextureFilter;
use yu_gfx::layer::BlendMode;
use yu_gfx::layer::CopyId;
use yu_gfx::layer::EngineValue;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::SizeU32;
use yu_gfx::layer::TextureRef;
use yu_gfx::op::CopyRegion;
use yu_gfx::path;
use yu_gfx::state::GfxState;
use yu_gfx::state::node::FrozenVersion;
use yu_test_support::evidence;

use crate::support::apply_cg_named_test;
use crate::support::state;

#[test]
fn composite_masked_transition_matches_compositor_evidence() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::nested_u8;

    let evidence = evidence!("render_compositor_vectors_game.flat.tsv");
    let mask_from_evidence = |base: &str| -> Vec<u8> {
        nested_u8(get(&evidence, &format!("{base}.mask")))
            .chunks_exact(4)
            .flat_map(|m| [m[2], m[1], m[0], m[3]])
            .collect()
    };
    let group_path = path::normalize(b"G/", None, false).path;
    for tag in [
        "op_ta0_t256",
        "op_ta0_t0",
        "op_ta0_t128_a128",
        "op_ta1_t256",
        "op_ta128_t64",
        "op_ta128_t64_a128",
        "op_ta128_t256",
        "op_ta256_t256",
        "op_ta64_t256",
        "op_ta256_t64",
        "op_ta256_t64_a128",
        "al_ta0_t256",
        "al_ta1_t64_a128",
        "al_ta128_t256",
        "al_ta128_t64_a128",
        "al_ta256_t64_a128",
        "al_ta256_t64_sa128",
        "al_ta256_t64_sa255",
    ] {
        let base = format!("r2_mask_transition_tid_ta.{tag}");
        let mask_rgba = mask_from_evidence(&base);
        let field = |name: &str| int(get(&evidence, &format!("{base}.params.{name}")));
        let (t, ta, la, flag7e, sa) = (
            field("progress") as i16,
            field("softness") as i16,
            field("layer_a") as i16,
            field("flag7e") == 1,
            field("src_alpha") as u8,
        );
        let expected = nested_u8(get(&evidence, &format!("{base}.pixels")));
        let mut state = state();
        apply_cg_named_test(
            &mut state,
            b"G/",
            None,
            &[
                (std::rc::Rc::from("Z"), EngineValue::Int(1), false),
                (std::rc::Rc::from("SX"), EngineValue::Int(4), false),
                (std::rc::Rc::from("SY"), EngineValue::Int(1), false),
            ],
        );
        let group = group_path.clone();
        let image = |state: &mut GfxState, id: &LayerId, pixels: Vec<u8>, key: &str| {
            let texture = std::rc::Rc::new(yu_gfx::surface::Texture {
                width: 4,
                height: 1,
                rgba: pixels,
            });
            let frozen = CopyId(state.next_copy());
            let surface = yu_gfx::FrozenSurface::Asset(
                yu_gfx::FrozenAsset::from_pixels(std::rc::Rc::from(key.as_bytes()), std::rc::Rc::clone(&texture))
                    .unwrap(),
            );
            state.frozen_pixels.insert(
                frozen,
                FrozenVersion {
                    owner: id.clone(),
                    surface,
                    tinted_glyph: false,
                },
            );
            state.create_image(id, TextureRef::Snapshot(frozen), Some(SizeU32 { width: 4, height: 1 }));
        };
        let background = path::normalize(b"G/D", None, false).path;
        image(&mut state, &background, [60, 40, 20, 255].repeat(4), "D");
        {
            let layer = Rc::make_mut(&mut state.nodes.get_mut(&background).unwrap().layer);
            layer.z = 10;
        }
        let mask = path::normalize(b"G/M", None, false).path;
        image(&mut state, &mask, mask_rgba, "M");
        {
            let layer = Rc::make_mut(&mut state.nodes.get_mut(&mask).unwrap().layer);
            layer.z = 1;
            layer.visible = false;
        }
        let source = path::normalize(b"G/S", None, false).path;
        image(&mut state, &source, [180, 200, 220, sa].repeat(4), "S");
        {
            let layer = Rc::make_mut(&mut state.nodes.get_mut(&source).unwrap().layer);
            layer.z = 20;
            layer.alpha = la;
            layer.alpha_aware = flag7e;
        }
        apply_cg_named_test(
            &mut state,
            b"G/S",
            None,
            &[
                (std::rc::Rc::from("T"), EngineValue::Int(i64::from(t)), false),
                (std::rc::Rc::from("TA"), EngineValue::Int(i64::from(ta)), false),
                (std::rc::Rc::from("TID"), EngineValue::Str(b"G/M".to_vec()), false),
            ],
        );
        let surface = state
            .freeze_composite(&group, CopyRegion::Full)
            .unwrap_or_else(|refusal| panic!("{tag}: composition refused: {refusal:?}"));
        let mut got = Vec::new();
        for x in 0..4 {
            let px = surface.pixel(x, 0).expect("pixel");
            got.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
        assert_eq!(got, expected, "{tag}");
    }
}

#[test]
fn non_normal_composite_uses_cropped_asset_origin() {
    let mut state = state();
    let path = LayerId::new(b"crop");
    state.create_image(&path, TextureRef::SolidBlack1x1, None);
    let mut layer = state.layer(&path).unwrap().clone();
    layer.blend = BlendMode::Add;
    layer.alpha = 256;
    let pixels = yu_gfx::surface::Texture {
        width: 2,
        height: 2,
        rgba: vec![10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 100, 110, 120, 255],
    };
    let asset =
        yu_gfx::FrozenAsset::from_pixels(std::rc::Rc::from(b"crop".as_slice()), std::rc::Rc::new(pixels)).unwrap();
    let surface = yu_gfx::FrozenSurface::Asset(asset).copy_region(
        CopyRegion::Partial {
            x: Some(1),
            y: Some(0),
            x2: Some(1),
            y2: Some(1),
        },
        SizeU32 { width: 1, height: 2 },
    );
    let mut composite = yu_gfx::surface::composite::Composite::new(SizeU32 { width: 1, height: 2 }, [0; 4]);
    composite
        .push(yu_gfx::surface::composite::CompositeLayerInput {
            surface,
            extent: SizeU32 { width: 1, height: 2 },
            x: 0,
            y: 0,
            layer: &layer,
            pixel_alpha: false,
            filters: TextureFilter::unknown(),
            transition: None,
        })
        .unwrap();
    let output = composite
        .finish(&yu_gfx::surface::composite::PendingCache::default())
        .unwrap();
    assert_eq!(output.pixel(0, 0), Some([40, 50, 60, 255]));
    assert_eq!(output.pixel(0, 1), Some([100, 110, 120, 255]));
}

#[test]
fn deferred_repaint_patches_preserve_pixels_and_share_base_across_edits() {
    use yu_gfx::op::CopyKind;
    use yu_gfx::op::ImageAction;

    let mut state = state();
    let group = path::normalize(b"G/", None, false).path;
    state.create_group(&group);
    {
        let node = state.nodes.get_mut(&group).unwrap();
        Rc::make_mut(&mut node.layer).status = yu_gfx::LayerStatus::Executable;
        Rc::make_mut(&mut node.layer).kind = yu_gfx::layer::LayerKind::Group {
            size: Some(SizeU32 { width: 4, height: 3 }),
        };
    }
    let s1 = path::normalize(b"G/S1", None, false).path;
    let s2 = path::normalize(b"G/S2", None, false).path;
    let mk_img = |st: &mut GfxState, id: &LayerId, rgba: Vec<u8>, tag: &str, size: SizeU32| {
        let texture = Rc::new(yu_gfx::surface::Texture {
            width: size.width,
            height: size.height,
            rgba,
        });
        let frozen = CopyId(st.next_copy());
        let surface =
            yu_gfx::FrozenSurface::Asset(yu_gfx::FrozenAsset::from_pixels(Rc::from(tag.as_bytes()), texture).unwrap());
        st.frozen_pixels.insert(
            frozen,
            FrozenVersion {
                owner: id.clone(),
                surface,
                tinted_glyph: false,
            },
        );
        st.create_image(id, TextureRef::Snapshot(frozen), Some(size));
    };
    mk_img(
        &mut state,
        &s1,
        [10, 20, 30, 200].repeat(12),
        "S1",
        SizeU32 { width: 4, height: 3 },
    );
    mk_img(
        &mut state,
        &s2,
        [100, 110, 120, 180].repeat(12),
        "S2",
        SizeU32 { width: 4, height: 3 },
    );
    for (id, z) in [(&s1, 10), (&s2, 20)] {
        let node = state.nodes.get_mut(id).unwrap();
        Rc::make_mut(&mut node.layer).status = yu_gfx::LayerStatus::Executable;
        Rc::make_mut(&mut node.layer).z = z;
    }

    let dest = LayerId::new(b":/W0/DST");
    state.create_image(&dest, TextureRef::None, Some(SizeU32 { width: 4, height: 3 }));
    state.cgact_copy(
        CopyKind::Copy,
        &group,
        &dest,
        yu_gfx::state::CopyOffsetPair {
            x: None,
            y: None,
            x2: None,
            y2: None,
        },
    );

    let expected_initial = state.freeze_composite(&group, CopyRegion::Full).expect("group freeze");
    let dest_surface = |st: &GfxState| match st.layer(&dest).unwrap().texture {
        TextureRef::Snapshot(id) => st.frozen_surface(id).unwrap().clone(),
        ref other => panic!("expected snapshot, got {other:?}"),
    };

    let snapshot0 = dest_surface(&state);
    assert_eq!(snapshot0.pending_depth(), expected_initial.pending_depth());
    assert_eq!(snapshot0.to_texture().rgba, expected_initial.to_texture().rgba);

    let rp2 = |st: &mut GfxState, region: [Option<f64>; 4], set: i64| {
        st.cgact_image(yu_gfx::op::ImageOpInput {
            name: "RECTPAINT2",
            action: ImageAction::RectPaint2,
            source: dest.clone(),
            target: None,
            set: Some(EngineValue::Int(set)),
            set2: None,
            set_str: None,
            sx: None,
            sy: None,
            x: region[0],
            y: region[1],
            x2: region[2],
            y2: region[3],
            region_from_fixed: false,
        });
    };

    let mut expected = expected_initial.to_texture();
    for (reg, alpha) in [
        ([Some(1.0), Some(1.0), Some(2.0), Some(2.0)], 17i64),
        ([None, None, None, None], 91),
        ([Some(0.0), Some(0.0), Some(1.0), Some(2.0)], 203),
    ] {
        let region_i64 = match reg {
            [Some(x), Some(y), Some(x2), Some(y2)] => Some((x as i64, y as i64, x2 as i64, y2 as i64)),
            _ => None,
        };
        yu_gfx::surface::Paint::Alpha(alpha as u8).apply(&mut expected, region_i64);
        rp2(&mut state, reg, alpha);
        let current = dest_surface(&state);
        assert_eq!(
            current.to_texture().rgba,
            expected.rgba,
            "repaint patch mismatch for {reg:?}"
        );
        assert_eq!(current.canvas(), SizeU32 { width: 4, height: 3 });
    }
}

#[test]
fn unmaterialized_composite_plan_exposes_layers_without_cpu_bake() {
    use yu_gfx::op::CopyKind;
    use yu_gfx::op::ImageAction;
    use yu_gfx::surface::composite::Composite;
    use yu_gfx::surface::composite::CompositeLayerInput;
    use yu_gfx::surface::composite::PendingCache;

    let size = SizeU32 { width: 4, height: 3 };
    let pixels = Rc::new(yu_gfx::surface::Texture {
        width: 4,
        height: 3,
        rgba: (0..12u32).flat_map(|i| [(i * 10) as u8, 50, 100, 255]).collect(),
    });
    let base_surface = yu_gfx::FrozenSurface::Asset(
        yu_gfx::FrozenAsset::from_pixels(Rc::from(b"plan-base".as_slice()), pixels).unwrap(),
    );

    let mut composite = Composite::new(size, [1, 2, 3, 255]);
    let layer_a = yu_gfx::Layer {
        alpha: 200,
        blend: BlendMode::Normal,
        ..Default::default()
    };
    composite
        .push(CompositeLayerInput {
            surface: base_surface.clone(),
            extent: size,
            x: 0,
            y: 0,
            layer: &layer_a,
            pixel_alpha: true,
            filters: TextureFilter::unknown(),
            transition: None,
        })
        .unwrap();
    let layer_b = yu_gfx::Layer {
        alpha: 128,
        blend: BlendMode::Add,
        ..Default::default()
    };
    composite
        .push(CompositeLayerInput {
            surface: base_surface,
            extent: size,
            x: 0,
            y: 0,
            layer: &layer_b,
            pixel_alpha: false,
            filters: TextureFilter::unknown(),
            transition: None,
        })
        .unwrap();
    let surface = composite.finish(&PendingCache::default()).unwrap();
    assert!(surface.pending_depth() > 0);
    let asset = match &surface {
        yu_gfx::FrozenSurface::Asset(asset) => asset,
        _ => panic!("expected composite asset"),
    };
    let plan = asset
        .unmaterialized_composite_plan()
        .expect("gpu plan available before materialization");
    assert_eq!(plan.layers.len(), 2);
    assert_eq!(plan.clear, [1, 2, 3, 255]);
    assert_eq!(
        (plan.layers[0].layer_a, plan.layers[1].mode_code),
        (200, BlendMode::Add.code())
    );
    assert!(plan.paints.is_empty());
    assert!(surface.pending_depth() > 0);

    let mut state = state();
    let group = path::normalize(b"PG/", None, false).path;
    state.create_group(&group);
    {
        let node = state.nodes.get_mut(&group).unwrap();
        let layer = Rc::make_mut(&mut node.layer);
        layer.status = yu_gfx::LayerStatus::Executable;
        layer.texture_status = yu_gfx::LayerStatus::Executable;
        layer.kind = yu_gfx::layer::LayerKind::Group { size: Some(size) };
    }
    let mut child_texs = Vec::new();
    for (idx, rgba) in [[40, 90, 160, 255], [120, 30, 60, 200]].into_iter().enumerate() {
        let child = path::normalize(format!("PG/C{idx}").as_bytes(), None, false).path;
        let child_tex = Rc::new(yu_gfx::surface::Texture {
            width: size.width,
            height: size.height,
            rgba: rgba.repeat((size.width * size.height) as usize),
        });
        child_texs.push(child_tex.clone());
        let child_frozen = CopyId(state.next_copy());
        state.frozen_pixels.insert(
            child_frozen,
            FrozenVersion {
                owner: child.clone(),
                surface: yu_gfx::FrozenSurface::Asset(
                    yu_gfx::FrozenAsset::from_pixels(Rc::from(format!("PG/C{idx}").as_bytes()), child_tex).unwrap(),
                ),
                tinted_glyph: false,
            },
        );
        state.create_image(&child, TextureRef::Snapshot(child_frozen), Some(size));
        let node = state.nodes.get_mut(&child).unwrap();
        let child_layer = Rc::make_mut(&mut node.layer);
        child_layer.status = yu_gfx::LayerStatus::Executable;
        child_layer.texture_status = yu_gfx::LayerStatus::Executable;
        child_layer.z = 10 + idx as i64;
    }

    let dest = LayerId::new(b":/W0/PLAN_DST");
    state.create_image(&dest, TextureRef::None, Some(size));
    state.cgact_copy(
        CopyKind::Copy,
        &group,
        &dest,
        yu_gfx::state::CopyOffsetPair {
            x: None,
            y: None,
            x2: None,
            y2: None,
        },
    );

    let dest_surface = |st: &GfxState| match st.layer(&dest).unwrap().texture {
        TextureRef::Snapshot(id) => st.frozen_surface(id).unwrap().clone(),
        ref other => panic!("expected snapshot, got {other:?}"),
    };
    assert!(dest_surface(&state).pending_depth() > 0);

    let mut reference = Composite::new(size, [0; 4]);
    for (idx, tex) in child_texs.iter().enumerate() {
        let l = yu_gfx::Layer {
            alpha: 256,
            ..Default::default()
        };
        reference
            .push(CompositeLayerInput {
                surface: yu_gfx::FrozenSurface::Asset(
                    yu_gfx::FrozenAsset::from_pixels(Rc::from(format!("ref-{idx}").as_bytes()), tex.clone()).unwrap(),
                ),
                extent: size,
                x: 0,
                y: 0,
                layer: &l,
                pixel_alpha: false,
                filters: TextureFilter::unknown(),
                transition: None,
            })
            .unwrap();
    }
    let mut expected = reference.finish(&PendingCache::default()).unwrap().to_texture();

    let mut expected_paints = Vec::new();
    for (tag, blue_alpha) in [("MSK1", 17u8), ("MSK2", 91u8)] {
        let mask_id = path::normalize(tag.as_bytes(), None, false).path;
        state.create_image(&mask_id, TextureRef::SolidBlack1x1, Some(size));
        {
            let node = state.nodes.get_mut(&mask_id).unwrap();
            let l = Rc::make_mut(&mut node.layer);
            l.fill = Some([0, 0, blue_alpha, 255]);
            l.texture_status = yu_gfx::LayerStatus::Executable;
        }
        apply_cg_named_test(
            &mut state,
            dest.as_bytes(),
            None,
            &[(
                std::rc::Rc::from("MID"),
                EngineValue::Str(tag.as_bytes().to_vec()),
                false,
            )],
        );
        yu_gfx::surface::Paint::Alpha(blue_alpha).apply(&mut expected, None);
        expected_paints.push((true, [0, 0, 0, blue_alpha], None));
        let current = dest_surface(&state);
        assert!(current.pending_depth() > 0, "MID mask patch must stay deferred");
        let yu_gfx::FrozenSurface::Asset(asset) = &current else {
            panic!("expected asset");
        };
        assert_eq!(asset.unmaterialized_composite_plan().unwrap().paints, expected_paints);
        assert!(current.pending_depth() > 0);
    }

    state.cgact_image(yu_gfx::op::ImageOpInput {
        name: "RECTPAINT2",
        action: ImageAction::RectPaint2,
        source: dest.clone(),
        target: None,
        set: Some(EngineValue::Int(201)),
        set2: None,
        set_str: None,
        sx: None,
        sy: None,
        x: None,
        y: None,
        x2: None,
        y2: None,
        region_from_fixed: false,
    });
    yu_gfx::surface::Paint::Alpha(201).apply(&mut expected, None);
    expected_paints.push((true, [0, 0, 0, 201], None));
    let current = dest_surface(&state);
    assert!(
        current.pending_depth() > 0,
        "full RectPaint2 alpha patch must stay deferred"
    );
    let yu_gfx::FrozenSurface::Asset(asset) = &current else {
        panic!("expected asset");
    };
    assert_eq!(asset.unmaterialized_composite_plan().unwrap().paints, expected_paints);
    assert!(current.pending_depth() > 0);

    let cpu = current.to_texture();
    assert_eq!(current.pending_depth(), 0);
    assert_eq!(asset.unmaterialized_composite_plan(), None);
    assert_eq!(cpu.rgba, expected.rgba);
}

#[test]
fn unmaterialized_composite_plan_refuses_inputs_the_gpu_composer_cannot_express() {
    use yu_gfx::frame::FilterMode;
    use yu_gfx::surface::composite::Composite;
    use yu_gfx::surface::composite::CompositeLayerInput;
    use yu_gfx::surface::composite::PendingCache;

    let size = SizeU32 { width: 4, height: 3 };
    let clear = [7, 8, 9, 255];
    let image = Rc::new(yu_gfx::surface::Texture {
        width: 4,
        height: 3,
        rgba: [200, 100, 50, 255].repeat(12),
    });
    let compose = |layer: &yu_gfx::Layer, filters: TextureFilter, x: i64| -> yu_gfx::FrozenSurface {
        let surface = yu_gfx::FrozenSurface::Asset(
            yu_gfx::FrozenAsset::from_pixels(Rc::from(b"plan-guard".as_slice()), Rc::clone(&image)).unwrap(),
        );
        let mut composite = Composite::new(size, clear);
        composite
            .push(CompositeLayerInput {
                surface,
                extent: size,
                x,
                y: 0,
                layer,
                pixel_alpha: false,
                filters,
                transition: None,
            })
            .unwrap();
        let surface = composite.finish(&PendingCache::default()).unwrap();
        assert!(
            surface.pending_depth() > 0,
            "the composite stays deferred until a reader arrives"
        );
        surface
    };
    let plan_of = |surface: &yu_gfx::FrozenSurface| {
        let yu_gfx::FrozenSurface::Asset(asset) = surface else {
            panic!("expected composite asset");
        };
        asset.unmaterialized_composite_plan()
    };
    let opaque = yu_gfx::Layer {
        alpha: 255,
        blend: BlendMode::Normal,
        ..Default::default()
    };
    let control = compose(&opaque, TextureFilter::unknown(), 0);
    assert_eq!(plan_of(&control).map(|plan| plan.layers.len()), Some(1));
    let opaque_pixels = control.to_texture().rgba;

    let transparent = yu_gfx::Layer {
        alpha: 0,
        ..opaque.clone()
    };
    let surface = compose(&transparent, TextureFilter::unknown(), 0);
    assert!(plan_of(&surface).is_none(), "a zero-alpha layer has no gpu form");
    assert_eq!(surface.to_texture().rgba, clear.repeat(12));

    let flipped = yu_gfx::Layer {
        transform: yu_gfx::layer::Transform {
            affine: yu_gfx::layer::Affine {
                bx: -10000.0,
                ..Default::default()
            },
            ..Default::default()
        },
        ..opaque.clone()
    };
    let surface = compose(&flipped, TextureFilter::unknown(), 4);
    assert!(plan_of(&surface).is_none(), "a mirrored layer has no gpu form");
    assert_eq!(surface.to_texture().rgba, opaque_pixels);

    let anisotropic = TextureFilter {
        mag: FilterMode::Anisotropic,
        min: FilterMode::Anisotropic,
        ..TextureFilter::unknown()
    };
    let surface = compose(&opaque, anisotropic, 0);
    assert!(plan_of(&surface).is_none(), "anisotropic sampling has no gpu form");
    assert_eq!(surface.to_texture().rgba, opaque_pixels);
}
#[test]
fn empty_file_canvas_layers_expose_gpu_plan_without_cpu_materialization() {
    use yu_gfx::surface::composite::Composite;
    use yu_gfx::surface::composite::CompositeLayerInput;
    use yu_gfx::surface::composite::PendingCache;

    let mut state = state();
    apply_cg_named_test(
        &mut state,
        b"CANVAS",
        None,
        &[
            (std::rc::Rc::from("FILE"), EngineValue::Str(Vec::new()), false),
            (std::rc::Rc::from("SX"), EngineValue::Int(32), false),
            (std::rc::Rc::from("SY"), EngineValue::Int(24), false),
            (std::rc::Rc::from("E"), EngineValue::Int(1), false),
            (std::rc::Rc::from("Z"), EngineValue::Int(1), false),
        ],
    );
    let canvas_id = path::normalize(b"CANVAS", None, false).path;
    let canvas_surface = state.layer_surface(&canvas_id).expect("FILE='' canvas surface");

    let mut composite = Composite::new(SizeU32 { width: 64, height: 48 }, [0, 0, 0, 0]);
    let layer = yu_gfx::Layer {
        alpha: 173,
        blend: BlendMode::Normal,
        ..Default::default()
    };
    composite
        .push(CompositeLayerInput {
            surface: canvas_surface,
            extent: SizeU32 { width: 32, height: 24 },
            x: 4,
            y: 6,
            layer: &layer,
            pixel_alpha: false,
            filters: TextureFilter::unknown(),
            transition: None,
        })
        .unwrap();

    let solid_layer = yu_gfx::Layer {
        alpha: 256,
        blend: BlendMode::Normal,
        ..Default::default()
    };
    composite
        .push(CompositeLayerInput {
            surface: {
                let fid = LayerId::new(b":/W0/SOLID_FILL");
                state.create_image(&fid, TextureRef::SolidBlack1x1, Some(SizeU32 { width: 32, height: 24 }));
                Rc::make_mut(&mut state.nodes.get_mut(&fid).unwrap().layer).fill = Some([200, 50, 30, 255]);
                state.layer_surface(&fid).unwrap()
            },
            extent: SizeU32 { width: 32, height: 24 },
            x: 20,
            y: 12,
            layer: &solid_layer,
            pixel_alpha: false,
            filters: TextureFilter::unknown(),
            transition: None,
        })
        .unwrap();

    let surface = composite.finish(&PendingCache::default()).unwrap();
    assert!(surface.pending_depth() > 0);
    let yu_gfx::FrozenSurface::Asset(asset) = &surface else {
        panic!("expected asset");
    };
    let plan = asset
        .unmaterialized_composite_plan()
        .expect("gpu plan covers FILE='' canvas and solid fills");
    assert_eq!(plan.layers.len(), 2);
    assert!(plan.layers[0].fill_canvas.is_some());
    assert!(plan.layers[1].solid.is_some());
    assert_eq!(
        surface.pending_depth(),
        1,
        "building the GPU plan must not CPU-materialize"
    );
}
