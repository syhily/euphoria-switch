use crate::TextureFactorRule;
use crate::json::primitives::esc_str;
use crate::layer::BlendMode;
use crate::layer::StageArg;
use crate::layer::StageOp;

pub fn blend_table_json() -> String {
    let mut out = String::new();
    out.push('[');
    for (i, m) in BlendMode::ALL.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"code\":");
        out.push_str(&m.code().to_string());
        out.push_str(",\"name\":");
        esc_str(&mut out, m.name());
        out.push_str(",\"confidence\":");
        esc_str(&mut out, m.confidence().as_str());
        out.push_str(",\"fixed\":");
        match m.fixed_state() {
            Some(s) => fixed_state(&mut out, &s),
            None => out.push_str("null"),
        }
        out.push('}');
    }
    out.push(']');
    out
}

pub(super) fn stage_arg(out: &mut String, a: Option<StageArg>) {
    match a {
        Some(a) => {
            out.push_str("{\"code\":");
            out.push_str(&a.d3d_code().to_string());
            out.push_str(",\"name\":");
            esc_str(
                &mut *out,
                match a {
                    StageArg::Diffuse => "diffuse",
                    StageArg::Current => "current",
                    StageArg::Texture => "texture",
                    StageArg::TFactor => "tfactor",
                },
            );
            out.push('}');
        }
        None => out.push_str("null"),
    }
}

pub(super) fn stage_op(out: &mut String, op: StageOp) {
    out.push_str("{\"code\":");
    out.push_str(&op.d3d_code().to_string());
    out.push_str(",\"name\":");
    esc_str(
        out,
        match op {
            StageOp::Disable => "disable",
            StageOp::SelectArg1 => "select_arg1",
            StageOp::SelectArg2 => "select_arg2",
            StageOp::Modulate => "modulate",
            StageOp::ModulateAlphaAddColor => "modulate_alpha_add_color",
        },
    );
    out.push('}');
}

pub(super) fn blend_factor(out: &mut String, b: crate::layer::BlendFactor) {
    out.push_str("{\"code\":");
    out.push_str(&b.d3d_code().to_string());
    out.push_str(",\"name\":");
    esc_str(
        out,
        match b {
            crate::layer::BlendFactor::Zero => "zero",
            crate::layer::BlendFactor::One => "one",
            crate::layer::BlendFactor::SrcColor => "src_color",
            crate::layer::BlendFactor::InvSrcColor => "inv_src_color",
            crate::layer::BlendFactor::SrcAlpha => "src_alpha",
            crate::layer::BlendFactor::InvSrcAlpha => "inv_src_alpha",
            crate::layer::BlendFactor::DestColor => "dest_color",
            crate::layer::BlendFactor::InvDestColor => "inv_dest_color",
        },
    );
    out.push('}');
}

pub(super) fn blend_op(out: &mut String, op: crate::layer::BlendOp) {
    out.push_str("{\"code\":");
    out.push_str(&op.d3d_code().to_string());
    out.push_str(",\"name\":");
    esc_str(
        out,
        match op {
            crate::layer::BlendOp::Add => "add",
            crate::layer::BlendOp::Subtract => "subtract",
            crate::layer::BlendOp::RevSubtract => "rev_subtract",
            crate::layer::BlendOp::Min => "min",
            crate::layer::BlendOp::Max => "max",
        },
    );
    out.push('}');
}

pub(super) fn fixed_state(out: &mut String, s: &crate::layer::FixedPipelineState) {
    out.push_str("{\"stages\":[");
    for (i, st) in s.stages.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"color_op\":");
        stage_op(out, st.color_op);
        out.push_str(",\"color_arg1\":");
        stage_arg(out, st.color_arg1);
        out.push_str(",\"color_arg2\":");
        stage_arg(out, st.color_arg2);
        out.push_str(",\"alpha_op\":");
        stage_op(out, st.alpha_op);
        out.push_str(",\"alpha_arg1\":");
        stage_arg(out, st.alpha_arg1);
        out.push_str(",\"alpha_arg2\":");
        stage_arg(out, st.alpha_arg2);
        out.push('}');
    }
    out.push_str("],\"texture_factor\":");
    esc_str(
        out,
        match s.texture_factor {
            TextureFactorRule::LayerAlphaBlack => "layer_alpha_black",
            TextureFactorRule::Unset => "unset",
            TextureFactorRule::OpaqueWhite => "opaque_white",
        },
    );
    out.push_str(",\"src_blend\":");
    blend_factor(out, s.src_blend);
    out.push_str(",\"dst_blend\":");
    blend_factor(out, s.dst_blend);
    out.push_str(",\"blend_op\":");
    blend_op(out, s.blend_op);
    out.push('}');
}
