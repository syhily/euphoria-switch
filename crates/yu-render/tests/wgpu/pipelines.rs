use yu_gfx::{BlendMode, FilterMode};
use yu_render::wgpu::pipelines::*;
use yu_test_support::evidence;
#[test]
fn sampler_filters_match_the_presentation_vectors() {
    use yu_test_support::evidence::{get, int};
    let evidence = evidence!("render_sampler_vectors.flat.tsv");
    let port_filter = |cfg: i64| match cfg {
        0 => FilterKind::Point,
        1 | 2 => FilterKind::Linear,
        other => panic!("unknown filter config {other}"),
    };
    let engine_filter = |case: &str, state: &str| -> String {
        let n = (0..)
            .find(|i| {
                !evidence
                    .iter()
                    .any(|(p, _)| p == &format!("{case}.samplers.{i}.state"))
            })
            .unwrap_or(0);
        (0..n)
            .find(|&i| {
                get(&evidence, &format!("{case}.samplers.{i}.state")).trim_matches('"') == state
            })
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
fn blend_state_matches_backend_capabilities() {
    for mode in BlendMode::ALL {
        let expected = matches!(
            mode,
            BlendMode::Normal
                | BlendMode::Add
                | BlendMode::Subtract
                | BlendMode::Multiply
                | BlendMode::Screen
                | BlendMode::Lighten
                | BlendMode::Darken
                | BlendMode::Exclusion
        );
        assert_eq!(blend_state(mode).is_some(), expected, "{}", mode.name());
    }
}

#[test]
fn lighten_darken_use_max_min() {
    let lighten = blend_state(BlendMode::Lighten).expect("lighten");
    assert_eq!(lighten.color.operation, wgpu::BlendOperation::Max);
    assert_eq!(lighten.alpha.operation, wgpu::BlendOperation::Max);
    let darken = blend_state(BlendMode::Darken).expect("darken");
    assert_eq!(darken.color.operation, wgpu::BlendOperation::Min);
    assert_eq!(darken.alpha.operation, wgpu::BlendOperation::Min);
}

#[test]
fn color_factor_modes_use_componentwise_d3d9_equivalents() {
    let multiply = blend_state(BlendMode::Multiply).expect("multiply");
    assert_eq!(multiply.color.src_factor, wgpu::BlendFactor::Zero);
    assert_eq!(multiply.color.dst_factor, wgpu::BlendFactor::Src);
    assert_eq!(multiply.alpha.dst_factor, wgpu::BlendFactor::Src);

    let screen = blend_state(BlendMode::Screen).expect("screen");
    assert_eq!(screen.color.src_factor, wgpu::BlendFactor::OneMinusDst);
    assert_eq!(screen.color.dst_factor, wgpu::BlendFactor::One);
    assert_eq!(screen.alpha.src_factor, wgpu::BlendFactor::OneMinusDst);

    let exclusion = blend_state(BlendMode::Exclusion).expect("exclusion");
    assert_eq!(exclusion.color.src_factor, wgpu::BlendFactor::OneMinusDst);
    assert_eq!(exclusion.color.dst_factor, wgpu::BlendFactor::OneMinusSrc);
    assert_eq!(exclusion.alpha.src_factor, wgpu::BlendFactor::OneMinusDst);
    assert_eq!(exclusion.alpha.dst_factor, wgpu::BlendFactor::OneMinusSrc);
}

#[test]
fn src_mode_follows_two_stage_state() {
    assert_eq!(src_mode(BlendMode::Normal), Some(0));
    assert_eq!(src_mode(BlendMode::Add), Some(0));
    assert_eq!(src_mode(BlendMode::Subtract), Some(1));
    assert_eq!(src_mode(BlendMode::Screen), Some(1));
    assert_eq!(src_mode(BlendMode::Lighten), Some(1));
    assert_eq!(src_mode(BlendMode::Darken), Some(2));
    assert_eq!(src_mode(BlendMode::Multiply), Some(2));
    assert_eq!(src_mode(BlendMode::Divide), None);
}

#[test]
fn normal_uses_d3d9_same_alpha_factor() {
    let state = blend_state(BlendMode::Normal).expect("normal");
    assert_eq!(state.color.src_factor, wgpu::BlendFactor::SrcAlpha);
    assert_eq!(state.color.dst_factor, wgpu::BlendFactor::OneMinusSrcAlpha);
    assert_eq!(state.color.operation, wgpu::BlendOperation::Add);

    assert_eq!(state.alpha.src_factor, wgpu::BlendFactor::SrcAlpha);
    assert_eq!(state.alpha.dst_factor, wgpu::BlendFactor::OneMinusSrcAlpha);
}

#[test]
fn add_and_subtract_use_reverse_engineered_d3d9_factors() {
    let add = blend_state(BlendMode::Add).expect("add");
    assert_eq!(add.color.src_factor, wgpu::BlendFactor::SrcAlpha);
    assert_eq!(add.color.dst_factor, wgpu::BlendFactor::One);
    assert_eq!(add.alpha.src_factor, wgpu::BlendFactor::SrcAlpha);
    assert_eq!(add.alpha.dst_factor, wgpu::BlendFactor::One);

    let sub = blend_state(BlendMode::Subtract).expect("subtract");
    assert_eq!(sub.color.src_factor, wgpu::BlendFactor::Zero);
    assert_eq!(sub.color.dst_factor, wgpu::BlendFactor::OneMinusSrc);
    assert_eq!(sub.color.operation, wgpu::BlendOperation::ReverseSubtract);
    assert_eq!(sub.alpha.src_factor, wgpu::BlendFactor::Zero);
    assert_eq!(sub.alpha.dst_factor, wgpu::BlendFactor::OneMinusSrc);
    assert_eq!(sub.alpha.operation, wgpu::BlendOperation::ReverseSubtract);
}

#[test]
fn filter_kind_maps_anisotropic_to_linear() {
    assert_eq!(FilterKind::from_mode(FilterMode::Point), FilterKind::Point);
    assert_eq!(
        FilterKind::from_mode(FilterMode::Linear),
        FilterKind::Linear
    );
    assert_eq!(
        FilterKind::from_mode(FilterMode::Anisotropic),
        FilterKind::Linear
    );
}
