use std::sync::Arc;

use p3_cg_vectors_match_0474_handler_tests::layer_path;
use p3_static_dynamic_tests::state;
use yu_gfx::layer::CopyId;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::SizeU32;
use yu_gfx::layer::TextureRef;
use yu_gfx::state::node::FrozenVersion;
use yu_gfx::state::*;
use yu_model::value::Value;
use yu_test_support::evidence;
use yu_test_support::evidence::get;
use yu_test_support::evidence::int;
use yu_test_support::evidence::nested_u8;

use super::*;

pub fn parse_command(command: &str) -> Vec<(String, Value)> {
    command
        .split_whitespace()
        .map(|token| {
            let (key, value) = token.split_once('=').expect("KEY=value");
            let parsed = if matches!(key, "ID" | "ID2") {
                Value::Str(value.as_bytes().to_vec())
            } else {
                let n: i64 = value.parse().expect("integer command value");
                Value::Int(n)
            };
            (key.to_string(), parsed)
        })
        .collect()
}

pub fn setup_dispatch_state() -> (GfxState, LayerId, LayerId) {
    let mut st = state();
    let a = layer_path("A");
    let b = layer_path("B");
    let key: std::rc::Rc<[u8]> = std::rc::Rc::from(b"A".as_slice());
    let mut rgba = Vec::with_capacity(4 * 4 * 4);
    for i in 0..16u8 {
        rgba.extend_from_slice(&[30 + i, 20 + i, 10 + i, 40 + i]);
    }
    let pixels = std::rc::Rc::new(yu_gfx::surface::Texture {
        width: 4,
        height: 4,
        rgba,
    });
    let surface = yu_gfx::FrozenSurface::Asset(
        yu_gfx::FrozenAsset::from_pixels(key, std::rc::Rc::clone(&pixels)).expect("gradient asset"),
    );
    let initial = CopyId(st.next_copy());
    st.frozen_pixels.insert(
        initial,
        FrozenVersion {
            owner: a.clone(),
            surface,
            tinted_glyph: false,
        },
    );
    st.create_image(&a, TextureRef::Snapshot(initial), Some(SizeU32 { width: 4, height: 4 }));
    st.create_image(&b, TextureRef::SolidBlack1x1, Some(SizeU32 { width: 4, height: 4 }));
    Arc::make_mut(&mut st.nodes.get_mut(&b).unwrap().layer).fill = Some([50, 100, 200, 255]);
    (st, a, b)
}

pub fn bgra(mut rgba: Vec<u8>) -> Vec<u8> {
    for px in rgba.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    rgba
}

#[test]
fn empty_canvas_vectors_are_engine_job_0x65_on_both_builds() {
    let sdk = evidence!("empty_canvas_flag_vectors.flat.tsv");
    let game = evidence!("empty_canvas_flag_vectors_game.flat.tsv");
    for (path, value) in &sdk {
        if !path.starts_with("aware_flag_") {
            assert_eq!(get(&game, path), value, "{path}");
        }
    }
    let diff = evidence!("empty_canvas_flag_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "identical_cases"), "3");
    assert_eq!(get(&diff, "differing_leaves"), "2");
    assert_eq!(get(&diff, "leaves.0.path"), "\"aware_flag_a256.pixels\"");
    assert_eq!(get(&diff, "leaves.1.path"), "\"aware_flag_a128.pixels\"");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(get(&diff, "twins.cg"), get(&check, "handlers.1.game"));
    for (case, alpha, rest) in [
        ("engine_flag_a256", 256, [0, 0, 0, 255]),
        ("engine_flag_a128", 128, [0, 128, 0, 255]),
    ] {
        let base = format!("{case}.");
        assert_eq!(int(get(&sdk, &format!("{base}flag7e"))), 0, "{case}: flag clear");
        assert_eq!(nested_u8(get(&sdk, &format!("{base}canvas_wh"))), [2, 2]);
        assert_eq!(nested_u8(get(&sdk, &format!("{base}canvas_0_0"))), [128, 128, 128, 0]);
        assert_eq!(nested_u8(get(&sdk, &format!("{base}canvas_other"))), [0, 0, 0, 255]);
        let jobs = get(&sdk, &format!("{base}jobs"));
        assert!(jobs.contains(&format!("[\"0x65\",0,{alpha},\"L\"]")), "{case}: {jobs}");
        let pixels = nested_u8(get(&sdk, &format!("{base}pixels")));
        let want = if alpha == 256 {
            [128, 128, 128, 0]
        } else {
            [64, 192, 64, 128]
        };
        assert_eq!(pixels[0..4], want, "{case}: pixel (0,0)");
        assert_eq!(pixels[4..8], rest, "{case}: pixel (1,0)");
    }
    assert!(get(&sdk, "aware_flag_a256.jobs").contains("\"0x67\""));
    assert_eq!(nested_u8(get(&sdk, "aware_flag_a256.pixels"))[0..4], [0, 254, 0, 254]);
    assert_eq!(nested_u8(get(&game, "aware_flag_a256.pixels"))[0..4], [0, 255, 0, 255]);
}
