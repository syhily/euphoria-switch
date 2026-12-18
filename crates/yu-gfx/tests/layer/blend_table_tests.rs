use yu_gfx::layer::*;
use yu_test_support::{evidence, repo_str};

#[test]
fn blend_factors_match_0474_presenter_states() {
    let mut rows = 0;
    for line in [
        repo_str!("/reverse/evidence/render_state_table.tsv"),
        repo_str!("/reverse/evidence/render_state_table_game.tsv"),
    ]
    .iter()
    .flat_map(|text| text.lines().skip(1))
    {
        let mut fields = line.split('\t');
        let code: u8 = fields.next().unwrap().parse().unwrap();
        let src = fields.next().unwrap();
        let dst = fields.next().unwrap();
        let op = fields.next().unwrap();
        let state = BlendMode::from_code(i64::from(code))
            .unwrap()
            .fixed_state()
            .unwrap();
        if src == "-" {
            assert!(matches!(
                BlendMode::from_code(i64::from(code)),
                Some(BlendMode::Divide | BlendMode::Difference)
            ));
        } else {
            assert_eq!(state.src_blend.d3d_code().to_string(), src, "MODE {code}");
            assert_eq!(state.dst_blend.d3d_code().to_string(), dst, "MODE {code}");
            assert_eq!(state.blend_op.d3d_code().to_string(), op, "MODE {code}");
        }
        rows += 1;
    }
    assert_eq!(rows, 20);
}

#[test]
fn sampler_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;
    let sdk = evidence!("render_sampler_vectors.flat.tsv");
    let game = evidence!("render_sampler_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("render_sampler_vectors_game_diff.flat.tsv");
    let mut identical = 0;
    for (path, value) in &diff {
        if path.ends_with(".identical") {
            assert_eq!(value, "true", "{path}");
            identical += 1;
        }
    }
    assert_eq!(identical, 4);
    assert_eq!(get(&diff, "identical_cases"), "4");
}

#[test]
fn fixed_pipeline_states_match_0474_presenter_vectors() {
    use yu_test_support::evidence::{get, ints, nested_u8};
    for evidence in [
        evidence!("render_state_vectors.flat.tsv"),
        evidence!("render_state_vectors_game.flat.tsv"),
    ] {
        let pairs = |path: &str| -> Vec<(i64, i64)> {
            get(&evidence, path)
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split("],[")
                .filter(|s| !s.trim().is_empty())
                .map(|s| {
                    let (a, b) = s.split_once(',').expect("pair");
                    (
                        a.trim().parse().expect("state"),
                        b.trim().parse().expect("value"),
                    )
                })
                .collect()
        };
        let triples = |path: &str| -> Vec<[u8; 3]> {
            nested_u8(get(&evidence, path))
                .chunks(3)
                .map(|c| [c[0], c[1], c[2]])
                .collect()
        };
        let state_of = |m: BlendMode| m.fixed_state().expect("every mode has a port state");
        for code in 0..10 {
            let base = format!("mode_{code}");
            let src = ints(get(&evidence, &format!("{base}.srcblend")));
            let dst = ints(get(&evidence, &format!("{base}.destblend")));
            let ops = ints(get(&evidence, &format!("{base}.blendop")));
            let stage_rows = triples(&format!("{base}.texture_stage"));
            let states = pairs(&format!("{base}.render_states"));
            assert_eq!(
                triples(&format!("{base}.draws")),
                vec![[5, 2, 84]],
                "MODE {code}: one TRIANGLESTRIP of 2 triangles, stride 84"
            );
            assert!(
                get(&evidence, &format!("{base}.samplers")).trim() == "[]"
                    && get(&evidence, &format!("{base}.fvf")).trim() == "[]"
                    && get(&evidence, &format!("{base}.declaration")).trim() == "[]",
                "MODE {code}: the presenter issues no sampler/FVF/declaration states"
            );
            let mode = BlendMode::from_code(code).unwrap();
            let state = state_of(mode);
            if mode.engine_effective() != mode {
                assert!(
                    src.is_empty() && dst.is_empty() && ops.is_empty() && stage_rows.is_empty(),
                    "MODE {code} takes the shader path: no fixed-function states"
                );
                continue;
            }
            assert_eq!(
                src,
                vec![i64::from(state.src_blend.d3d_code())],
                "MODE {code} SRCBLEND"
            );
            assert_eq!(
                dst,
                vec![i64::from(state.dst_blend.d3d_code())],
                "MODE {code} DESTBLEND"
            );
            assert_eq!(
                ops,
                vec![i64::from(state.blend_op.d3d_code())],
                "MODE {code} BLENDOP"
            );
            let texture_factor: Vec<i64> = states
                .iter()
                .filter(|(s, _)| *s == 60)
                .map(|(_, v)| *v)
                .collect();
            let expected_factor: Vec<i64> = match state.texture_factor {
                TextureFactorRule::LayerAlphaBlack => vec![0xff00_0000],
                TextureFactorRule::Unset => Vec::new(),
                TextureFactorRule::OpaqueWhite => vec![0xffff_ffff],
            };
            let picked: Vec<(i64, i64)> = states
                .iter()
                .copied()
                .filter(|(s, _)| matches!(s, 19 | 20 | 171))
                .collect();
            assert_eq!(
                picked,
                vec![(19, src[0]), (20, dst[0]), (171, ops[0])],
                "MODE {code}: SRCBLEND, DESTBLEND, BLENDOP in that order"
            );
            assert_eq!(texture_factor, expected_factor, "MODE {code} TEXTUREFACTOR");
            for stage in 0..3u8 {
                let mut seen = [None; 7];
                for [s, kind, value] in &stage_rows {
                    if *s == stage {
                        seen[usize::from(*kind)] = Some(*value);
                    }
                }
                if stage as usize >= state.stages.len() {
                    assert_eq!(
                        (seen[1], seen[4]),
                        (Some(1), Some(1)),
                        "MODE {code} stage {stage}: tail stages are DISABLE"
                    );
                    continue;
                }
                let model = &state.stages[usize::from(stage)];
                let want = [
                    Some(model.color_op.d3d_code()),
                    model.color_arg1.map(|a| a.d3d_code()),
                    model.color_arg2.map(|a| a.d3d_code()),
                    Some(model.alpha_op.d3d_code()),
                    model.alpha_arg1.map(|a| a.d3d_code()),
                    model.alpha_arg2.map(|a| a.d3d_code()),
                ];
                for kind in 1..=6 {
                    assert_eq!(
                        seen[kind],
                        want[kind - 1],
                        "MODE {code} stage {stage} state {kind}"
                    );
                }
            }
        }
    }
    let diff = evidence!("render_state_vectors_game_diff.flat.tsv");
    for mode in 0..10 {
        assert_eq!(get(&diff, &format!("mode_{mode}.identical")), "true");
    }
    assert_eq!(get(&diff, "identical_modes"), "10");
}
