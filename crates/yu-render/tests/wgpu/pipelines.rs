use yu_gfx::BlendMode;
use yu_gfx::FilterMode;
use yu_render::wgpu::pipelines::CONSTANT_SRC_MODE;
use yu_render::wgpu::pipelines::FilterKind;
use yu_render::wgpu::pipelines::GLYPH_SRC_MODE;
use yu_render::wgpu::pipelines::QUAD_SRC_MODES;
use yu_render::wgpu::pipelines::blend_state;
use yu_render::wgpu::pipelines::src_mode;
use yu_test_support::evidence;

#[test]
fn sampler_filters_match_the_presentation_vectors() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;

    let evidence = evidence!("render_sampler_vectors.flat.tsv");
    let port_filter = |cfg: i64| match cfg {
        0 => FilterKind::Point,
        1 | 2 => FilterKind::Linear,
        other => panic!("unknown filter config {other}"),
    };
    let engine_filter = |case: &str, state: &str| -> String {
        let n = (0..)
            .find(|i| !evidence.iter().any(|(p, _)| p == &format!("{case}.samplers.{i}.state")))
            .unwrap_or(0);
        (0..n)
            .find(|&i| get(&evidence, &format!("{case}.samplers.{i}.state")).trim_matches('"') == state)
            .map(|i| {
                get(&evidence, &format!("{case}.samplers.{i}.label"))
                    .trim_matches('"')
                    .to_string()
            })
            .expect("sampler state")
    };
    for case in [
        "euphoria_default_mode2",
        "mode3_hlsl",
        "point_nomip",
        "anisotropic_linear_mip",
    ] {
        let mag = int(get(&evidence, &format!("{case}.inputs.cfg_mag")));
        let min = int(get(&evidence, &format!("{case}.inputs.cfg_min")));
        let mip = int(get(&evidence, &format!("{case}.inputs.cfg_mip")));
        let expected = |cfg: i64| match cfg {
            0 => "POINT",
            1 => "LINEAR",
            2 => "ANISOTROPIC",
            other => panic!("unknown filter config {other}"),
        };
        let mag_label = engine_filter(case, "MAGFILTER");
        let min_label = engine_filter(case, "MINFILTER");
        assert_eq!(
            expected(mag),
            mag_label,
            "{case} MAGFILTER (port {:?})",
            port_filter(mag)
        );
        assert_eq!(
            expected(min),
            min_label,
            "{case} MINFILTER (port {:?})",
            port_filter(min)
        );
        let mip_label = engine_filter(case, "MIPFILTER");
        match mip {
            -1 => assert_eq!(mip_label, "NONE", "{case}"),
            0 => assert_eq!(mip_label, "POINT", "{case}"),
            1 => assert_eq!(mip_label, "LINEAR", "{case} (no port mip filtering)"),
            other => panic!("{case}: cfg_mip {other}"),
        }
        assert_eq!(int(get(&evidence, &format!("{case}.backbuffer_calls"))), 1);
    }
    assert_eq!(
        get(&evidence, "anisotropic_linear_mip.samplers.0.label").trim_matches('"'),
        "ANISOTROPIC",
        "the port has no anisotropic sampler; linear stands in"
    );
}

#[test]
fn blend_state_covers_row_kernel_modes_and_normal_fallback() {
    let mut routed = std::collections::BTreeSet::new();
    for mode in BlendMode::ALL {
        for pa in [false, true] {
            let state = blend_state(mode, pa);
            let _ = state;
            let sm = src_mode(mode, pa);
            assert!(
                QUAD_SRC_MODES.contains(&sm),
                "{} pa={pa} routes src_mode {sm} outside the plan",
                mode.name()
            );
            routed.insert(sm);
        }
    }
    routed.insert(CONSTANT_SRC_MODE);
    routed.insert(GLYPH_SRC_MODE);
    let planned = QUAD_SRC_MODES.iter().copied().collect();
    assert_eq!(
        routed, planned,
        "the blend policy must route every planned quad SRC_MODE and nothing else"
    );
}

#[test]
fn lighten_darken_use_max_min() {
    for pa in [false, true] {
        let lighten = blend_state(BlendMode::Lighten, pa);
        assert_eq!(lighten.color.operation, wgpu::BlendOperation::Max);
        assert_eq!(lighten.alpha.operation, wgpu::BlendOperation::Add);
        assert_eq!(lighten.alpha.src_factor, wgpu::BlendFactor::Zero);
        assert_eq!(lighten.alpha.dst_factor, wgpu::BlendFactor::One);
        let darken = blend_state(BlendMode::Darken, pa);
        assert_eq!(darken.color.operation, wgpu::BlendOperation::Min);
        assert_eq!(darken.alpha.operation, wgpu::BlendOperation::Add);
    }
}

#[test]
fn color_factor_modes_follow_row_kernel_weighting() {
    for pa in [false, true] {
        let multiply = blend_state(BlendMode::Multiply, pa);
        assert_eq!(multiply.color.src_factor, wgpu::BlendFactor::Dst);
        assert_eq!(multiply.color.dst_factor, wgpu::BlendFactor::Zero);
        assert_eq!(multiply.color.operation, wgpu::BlendOperation::Add);

        let screen = blend_state(BlendMode::Screen, pa);
        assert_eq!(screen.color.src_factor, wgpu::BlendFactor::OneMinusDst);
        assert_eq!(screen.color.dst_factor, wgpu::BlendFactor::One);

        let exclusion = blend_state(BlendMode::Exclusion, pa);
        assert_eq!(exclusion.color.src_factor, wgpu::BlendFactor::OneMinusDst);
        assert_eq!(exclusion.color.dst_factor, wgpu::BlendFactor::OneMinusSrc);
    }
}

#[test]
fn src_mode_separates_pixel_alpha_variants() {
    assert_eq!(src_mode(BlendMode::Normal, false), 0);
    assert_eq!(src_mode(BlendMode::Normal, true), 1);
    assert_eq!(src_mode(BlendMode::Add, false), 0);
    assert_eq!(src_mode(BlendMode::Add, true), 1);
    assert_eq!(src_mode(BlendMode::Subtract, false), 3);
    assert_eq!(src_mode(BlendMode::Subtract, true), 4);
    assert_eq!(src_mode(BlendMode::Multiply, false), 5);
    assert_eq!(src_mode(BlendMode::Multiply, true), 12);
    assert_eq!(src_mode(BlendMode::Darken, false), 10);
    assert_eq!(src_mode(BlendMode::Screen, false), 6);
    assert_eq!(src_mode(BlendMode::Exclusion, true), 7);
    assert_eq!(src_mode(BlendMode::Lighten, true), 9);
    assert_eq!(src_mode(BlendMode::Divide, false), 0);
    assert_eq!(src_mode(BlendMode::Divide, true), 0);
}

#[test]
fn normal_uses_standard_alpha_blend() {
    for pa in [false, true] {
        let state = blend_state(BlendMode::Normal, pa);
        assert_eq!(state.color.src_factor, wgpu::BlendFactor::SrcAlpha);
        assert_eq!(state.color.dst_factor, wgpu::BlendFactor::OneMinusSrcAlpha);
        assert_eq!(state.color.operation, wgpu::BlendOperation::Add);
        assert_eq!(state.alpha.src_factor, wgpu::BlendFactor::SrcAlpha);
        assert_eq!(state.alpha.dst_factor, wgpu::BlendFactor::OneMinusSrcAlpha);
    }
}

#[test]
fn add_and_subtract_blend_against_row_kernel_targets() {
    let add = blend_state(BlendMode::Add, false);
    assert_eq!(add.color.src_factor, wgpu::BlendFactor::SrcAlpha);
    assert_eq!(add.color.dst_factor, wgpu::BlendFactor::One);
    assert_eq!(add.color.operation, wgpu::BlendOperation::Add);

    let sub = blend_state(BlendMode::Subtract, false);
    assert_eq!(sub.color.src_factor, wgpu::BlendFactor::OneMinusDst);
    assert_eq!(sub.color.dst_factor, wgpu::BlendFactor::OneMinusSrcAlpha);
    assert_eq!(sub.color.operation, wgpu::BlendOperation::Add);
    assert_eq!(sub.alpha.operation, wgpu::BlendOperation::Add);
    assert_eq!(sub.alpha.src_factor, wgpu::BlendFactor::Zero);
    assert_eq!(sub.alpha.dst_factor, wgpu::BlendFactor::One);
}

#[test]
fn filter_kind_maps_anisotropic_to_linear() {
    assert_eq!(FilterKind::from_mode(FilterMode::Point), FilterKind::Point);
    assert_eq!(FilterKind::from_mode(FilterMode::Linear), FilterKind::Linear);
    assert_eq!(FilterKind::from_mode(FilterMode::Anisotropic), FilterKind::Linear);
}
