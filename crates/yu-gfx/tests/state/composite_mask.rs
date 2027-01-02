mod plan;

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
            let frozen = CopyId(state.surfaces.next_copy());
            let surface = yu_gfx::FrozenSurface::Asset(
                yu_gfx::FrozenAsset::from_pixels(std::rc::Rc::from(key.as_bytes()), std::rc::Rc::clone(&texture))
                    .unwrap(),
            );
            state.surfaces.frozen_pixels.insert(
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
            let layer = Rc::make_mut(&mut state.tree.nodes.get_mut(&background).unwrap().layer);
            layer.z = 10;
        }
        let mask = path::normalize(b"G/M", None, false).path;
        image(&mut state, &mask, mask_rgba, "M");
        {
            let layer = Rc::make_mut(&mut state.tree.nodes.get_mut(&mask).unwrap().layer);
            layer.z = 1;
            layer.visible = false;
        }
        let source = path::normalize(b"G/S", None, false).path;
        image(&mut state, &source, [180, 200, 220, sa].repeat(4), "S");
        {
            let layer = Rc::make_mut(&mut state.tree.nodes.get_mut(&source).unwrap().layer);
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
    let mut layer = state.tree.layer(&path).unwrap().clone();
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
        let node = state.tree.nodes.get_mut(&group).unwrap();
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
        let frozen = CopyId(st.surfaces.next_copy());
        let surface =
            yu_gfx::FrozenSurface::Asset(yu_gfx::FrozenAsset::from_pixels(Rc::from(tag.as_bytes()), texture).unwrap());
        st.surfaces.frozen_pixels.insert(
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
        let node = state.tree.nodes.get_mut(id).unwrap();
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
    let dest_surface = |st: &GfxState| match st.tree.layer(&dest).unwrap().texture {
        TextureRef::Snapshot(id) => st.surfaces.frozen_surface(id).unwrap().clone(),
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
