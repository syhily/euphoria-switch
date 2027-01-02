use std::rc::Rc;

use yu_gfx::frame::TextureFilter;
use yu_gfx::layer::BlendMode;
use yu_gfx::layer::CopyId;
use yu_gfx::layer::EngineValue;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::SizeU32;
use yu_gfx::layer::TextureRef;
use yu_gfx::path;
use yu_gfx::state::GfxState;
use yu_gfx::state::node::FrozenVersion;

use crate::support::apply_cg_named_test;
use crate::support::state;

#[test]
fn unmaterialized_composite_plan_exposes_layers_without_cpu_bake() {
    use yu_gfx::op::CopyKind;
    use yu_gfx::op::ImageAction;
    use yu_gfx::surface::composite::Composite;
    use yu_gfx::surface::composite::CompositeLayerInput;
    use yu_gfx::surface::composite::PendingCache;

    let size = SizeU32 { width: 4, height: 3 };
    let pixels = yu_gfx::Pixels::new(yu_gfx::surface::Texture {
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
        let node = state.tree.nodes.get_mut(&group).unwrap();
        let layer = Rc::make_mut(&mut node.layer);
        layer.status = yu_gfx::LayerStatus::Executable;
        layer.texture_status = yu_gfx::LayerStatus::Executable;
        layer.kind = yu_gfx::layer::LayerKind::Group { size: Some(size) };
    }
    let mut child_texs = Vec::new();
    for (idx, rgba) in [[40, 90, 160, 255], [120, 30, 60, 200]].into_iter().enumerate() {
        let child = path::normalize(format!("PG/C{idx}").as_bytes(), None, false).path;
        let child_tex = yu_gfx::Pixels::new(yu_gfx::surface::Texture {
            width: size.width,
            height: size.height,
            rgba: rgba.repeat((size.width * size.height) as usize),
        });
        child_texs.push(child_tex.share());
        let child_frozen = CopyId(state.surfaces.next_copy());
        state.surfaces.frozen_pixels.insert(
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
        let node = state.tree.nodes.get_mut(&child).unwrap();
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

    let dest_surface = |st: &GfxState| match st.tree.layer(&dest).unwrap().texture {
        TextureRef::Snapshot(id) => st.surfaces.frozen_surface(id).unwrap().clone(),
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
                    yu_gfx::FrozenAsset::from_pixels(Rc::from(format!("ref-{idx}").as_bytes()), tex.share()).unwrap(),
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
            let node = state.tree.nodes.get_mut(&mask_id).unwrap();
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
    let image = yu_gfx::Pixels::new(yu_gfx::surface::Texture {
        width: 4,
        height: 3,
        rgba: [200, 100, 50, 255].repeat(12),
    });
    let compose = |layer: &yu_gfx::Layer, filters: TextureFilter, x: i64| -> yu_gfx::FrozenSurface {
        let surface = yu_gfx::FrozenSurface::Asset(
            yu_gfx::FrozenAsset::from_pixels(Rc::from(b"plan-guard".as_slice()), image.share()).unwrap(),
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
                Rc::make_mut(&mut state.tree.nodes.get_mut(&fid).unwrap().layer).fill = Some([200, 50, 30, 255]);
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
