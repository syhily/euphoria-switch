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
use yu_gfx::state::node::FrozenVersion;
use yu_gfx::state::*;
use yu_test_support::evidence;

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
        state.apply_cg_resolved(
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
        image(&mut state, &mask, mask_rgba.clone(), "M");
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
        state.apply_cg_resolved(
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
            .unwrap_or_else(|| panic!("{tag}: composition"));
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
