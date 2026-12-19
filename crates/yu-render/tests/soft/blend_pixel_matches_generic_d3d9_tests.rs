use render::stage_reduce;
use yu_gfx::BlendMode;
use yu_gfx::surface::composite::blend_pixel;
use yu_gfx::surface::composite::mul255;
use yu_render::soft::render::*;

use super::*;

const BLEND_GRID: &[([u8; 4], [u8; 4], u8)] = &[
    ([0, 0, 0, 0], [0, 0, 0, 0], 0),
    ([0, 0, 0, 0], [0, 0, 0, 0], 255),
    ([255, 255, 255, 255], [255, 255, 255, 255], 255),
    ([255, 255, 255, 255], [255, 255, 255, 255], 128),
    ([0, 0, 0, 255], [255, 255, 255, 255], 128),
    ([10, 20, 30, 40], [50, 60, 70, 80], 0),
    ([10, 20, 30, 40], [50, 60, 70, 80], 128),
    ([10, 20, 30, 40], [50, 60, 70, 80], 255),
    ([100, 150, 200, 255], [200, 100, 50, 255], 128),
    ([100, 150, 200, 255], [200, 100, 50, 255], 64),
    ([37, 41, 43, 211], [13, 244, 99, 7], 192),
    ([128, 128, 128, 128], [200, 200, 200, 255], 128),
];

fn d3d9_equation_from_state(
    dst: [u8; 4],
    reduced_src: [u8; 3],
    src_alpha: u8,
    state: &yu_gfx::FixedPipelineState,
) -> [u8; 4] {
    let q = |v: f64| v.round().clamp(0.0, 255.0) as u8;
    let s: [f64; 4] = [
        f64::from(reduced_src[0]),
        f64::from(reduced_src[1]),
        f64::from(reduced_src[2]),
        f64::from(src_alpha),
    ];
    let d: [f64; 4] = dst.map(f64::from);

    let factor = |kind: yu_gfx::BlendFactor| -> [f64; 4] {
        match kind {
            yu_gfx::BlendFactor::Zero => [0.0; 4],
            yu_gfx::BlendFactor::One => [1.0; 4],
            yu_gfx::BlendFactor::SrcColor => s.map(|c| c / 255.0),
            yu_gfx::BlendFactor::InvSrcColor => s.map(|c| 1.0 - c / 255.0),
            yu_gfx::BlendFactor::SrcAlpha => [s[3] / 255.0; 4],
            yu_gfx::BlendFactor::InvSrcAlpha => [1.0 - s[3] / 255.0; 4],
            yu_gfx::BlendFactor::DestColor => d.map(|c| c / 255.0),
            yu_gfx::BlendFactor::InvDestColor => d.map(|c| 1.0 - c / 255.0),
        }
    };
    let fs = factor(state.src_blend);
    let fd = factor(state.dst_blend);
    let mut out = [0u8; 4];
    for i in 0..4 {
        let v = match state.blend_op {
            yu_gfx::BlendOp::Add => s[i] * fs[i] + d[i] * fd[i],
            yu_gfx::BlendOp::Subtract => s[i] * fs[i] - d[i] * fd[i],
            yu_gfx::BlendOp::RevSubtract => d[i] * fd[i] - s[i] * fs[i],
            yu_gfx::BlendOp::Min => s[i].min(d[i]),
            yu_gfx::BlendOp::Max => s[i].max(d[i]),
        };
        out[i] = q(v);
    }
    out
}

#[test]
fn blend_pixel_matches_generic_d3d9_equation_from_state_table() {
    for mode in BlendMode::ALL {
        assert_eq!(
            supported_blend(mode).is_some(),
            mode.fixed_state().is_some(),
            "mode {} executable set disagrees with the state table",
            mode.code()
        );
        let Some(state) = mode.fixed_state() else {
            continue;
        };
        for &(dst, src, layer_alpha) in BLEND_GRID {
            let src_alpha = mul255(src[3], layer_alpha);
            let got = blend_pixel(dst, src, layer_alpha, src_alpha, mode);
            let a = f64::from(src_alpha) / 255.0;
            let layer = f64::from(layer_alpha) / 255.0;
            let q = |v: f64| v.round().clamp(0.0, 255.0) as u8;
            let (s0, s1, s2) = stage_reduce(src, layer, a, mode);
            let reduced = [q(s0 * 255.0), q(s1 * 255.0), q(s2 * 255.0)];
            let expected = d3d9_equation_from_state(dst, reduced, src_alpha, &state);
            assert_eq!(
                got,
                expected,
                "mode {} dst={dst:?} src={src:?} A={layer_alpha}",
                mode.code()
            );
        }
    }
}
