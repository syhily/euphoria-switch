mod affine;
mod size;

use affine::apply_affine_param;
use size::resolve_layer_size;
use yu_diag::Diag;

use crate::BlendConfidence;
use crate::error;
use crate::layer::BlendMode;
use crate::layer::EngineValue;
use crate::layer::Layer;
use crate::layer::LayerStatus;
use crate::layer::SizeU32;
use crate::layer::Transition;
use crate::path;
use crate::state::dispatch::mark_param_unimplemented;
use crate::state::query::compound_cg_value;
use crate::state::query::trunc_f64_to_i64;

fn keyword_int(v: &EngineValue) -> Option<i64> {
    match v {
        EngineValue::Int(i) => Some(*i),
        EngineValue::Float(f) => Some(trunc_f64_to_i64(*f)),
        EngineValue::Str(_) => None,
    }
}
pub fn apply_layer_params(
    layer: &mut Layer,
    params: &[(std::rc::Rc<str>, EngineValue, bool)],
    compound: &[(std::rc::Rc<str>, u8)],
    is_group: bool,
    copy_rect: Option<Option<SizeU32>>,
) -> Vec<Diag> {
    let mut diags = Vec::new();

    layer.param_status = LayerStatus::Executable;
    let mut sx: Option<i64> = None;
    let mut sy: Option<i64> = None;

    let mut affine_touched = false;

    let effect_fields_before = layer.transform.affine.has_unimplemented_effect_fields();
    for (name, value, offset) in params {
        let op = compound
            .iter()
            .find_map(|(candidate, op)| (candidate == name).then_some(*op))
            .unwrap_or(0);
        let computed = (op >= 3).then(|| compound_cg_value(layer, name, value, op));
        let value = computed.as_ref().unwrap_or(value);
        let offset = if op >= 3 { &false } else { offset };
        match &**name {
            "FILE" | "ID" | "IDNO" => {}
            "E" => match keyword_int(value) {
                Some(n) => layer.set_pending_visible(n != 0),
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `E` expects an integer",
                )),
            },
            "A" => match keyword_int(value) {
                Some(n) => layer.set_pending_alpha(n, *offset),
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `A` expects an integer",
                )),
            },

            "X" => match keyword_int(value) {
                Some(n) => {
                    let v = n as f64;
                    layer.transform.x = if *offset { layer.transform.x + v } else { v };
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `X` expects a number",
                )),
            },
            "Y" => match keyword_int(value) {
                Some(n) => {
                    let v = n as f64;
                    layer.transform.y = if *offset { layer.transform.y + v } else { v };
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `Y` expects a number",
                )),
            },
            "Z" => match keyword_int(value) {
                Some(n) => {
                    layer.z = if *offset { layer.z + n } else { n };
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `Z` expects a number",
                )),
            },
            "SX" => sx = keyword_int(value),
            "SY" => sy = keyword_int(value),

            "TEX" => match keyword_int(value) {
                Some(n) => {
                    layer.extra.insert(std::rc::Rc::from("TEX"), EngineValue::Int(n));
                    layer.tex = n;
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `TEX` expects an integer",
                )),
            },
            "MODE" => {
                match keyword_int(value) {
                    Some(n) => match BlendMode::from_code(n) {
                        Some(m) => {
                            layer.blend = m;
                            match m.confidence() {
                                BlendConfidence::Confirmed | BlendConfidence::Likely => {}

                                BlendConfidence::Unsupported => {}
                                BlendConfidence::Unverified => {
                                    mark_param_unimplemented(layer, "gfx.blend.unverified");
                                    diags.push(error::unimplemented(
                                    error::code::BLEND_UNVERIFIED,
                                    format!("MODE={n} ({}) fixed-pipeline state is evidenced; semantics not cross-checked", m.name()),
                                ));
                                }
                                BlendConfidence::Unimplemented => {
                                    mark_param_unimplemented(layer, "gfx.blend.unsupported");
                                    diags.push(error::unimplemented(
                                        error::code::BLEND_UNSUPPORTED,
                                        format!("MODE={n} ({}) shader path is not evidenced", m.name()),
                                    ));
                                }
                            }
                        }
                        None => {
                            layer.extra.insert(std::rc::Rc::from("MODE"), EngineValue::Int(n));
                            mark_param_unimplemented(layer, "gfx.blend.unsupported");
                            diags.push(error::unimplemented(
                                error::code::BLEND_UNSUPPORTED,
                                format!("MODE={n} outside the manual's 0..18"),
                            ));
                        }
                    },
                    None => diags.push(error::recoverable(
                        error::code::ARG_TYPE,
                        "argument `MODE` expects an integer",
                    )),
                }
            }
            "T" | "TA" => {
                let Some(n) = keyword_int(value) else {
                    diags.push(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("argument `{name}` expects an integer"),
                    ));
                    continue;
                };
                let Ok(v) = i16::try_from(n) else {
                    diags.push(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("argument `{name}={n}` exceeds the s16 storage range"),
                    ));
                    continue;
                };
                let t = layer.transition.get_or_insert_with(Transition::default);
                if &**name == "T" {
                    t.t = v;
                } else {
                    t.ta = v;
                }
            }

            "TIDNO" => match keyword_int(value) {
                Some(n) => {
                    let t = layer.transition.get_or_insert_with(Transition::default);
                    t.tid_no = Some(n);
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `TIDNO` expects an integer",
                )),
            },
            "TID" => match value.as_bytes() {
                Some([]) => {
                    let t = layer.transition.get_or_insert_with(Transition::default);
                    t.tid = None;
                    t.tid_raw = Some(Vec::new());
                    t.tid_no = None;
                }
                Some(b) => {
                    let t = layer.transition.get_or_insert_with(Transition::default);
                    t.tid_raw = Some(b.to_vec());
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `TID` expects a string",
                )),
            },
            "MID" => match value.as_bytes() {
                Some([]) => layer.mask = None,
                Some(b) => {
                    layer.mask = Some(path::normalize(b, None, false).path);
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `MID` expects a string",
                )),
            },

            "RID" => {
                layer.extra.insert(std::rc::Rc::clone(name), value.clone());
                mark_param_unimplemented(layer, "gfx.image.rid.unsupported");
                diags.push(error::unimplemented(
                    error::code::IMAGE_RID_UNSUPPORTED,
                    "the `RID` resource-map image path is not implemented (no resource provider)",
                ));
            }

            "LINT" | "LINT2" | "REMALLOC" => {
                layer.extra.insert(std::rc::Rc::clone(name), value.clone());
            }

            "TSX" | "TSY" | "MFILE" | "CASH" => {
                layer.extra.insert(std::rc::Rc::clone(name), value.clone());
            }

            "DXDRAW" => {
                layer.extra.insert(std::rc::Rc::clone(name), value.clone());
            }

            "MIPMAP" | "DXBUF" => {
                layer.extra.insert(std::rc::Rc::clone(name), value.clone());
            }

            "FX" | "FY" | "FBX" | "FBY" | "FCX" | "FCY" | "FEX" | "FEY" | "FEZ" | "FRX" | "FRY" | "FRZ" | "FSD"
            | "FMD" | "FQU" | "F" => {
                affine_touched |= apply_affine_param(layer, name, value, *offset, &mut diags);
            }
            "FID" => {
                layer.extra.insert(std::rc::Rc::clone(name), value.clone());
            }
            other => {
                layer.extra.insert(std::rc::Rc::from(other), value.clone());
                diags.push(error::unimplemented(
                    error::code::PARAM_NONVISUAL,
                    format!("argument `{other}` kept as-is; visual semantics unclassified"),
                ));
            }
        }
    }

    if let Some(t) = &mut layer.transition {
        if let Some(raw) = &t.tid_raw {
            t.tid = if raw.is_empty() {
                None
            } else {
                Some(path::normalize(raw, t.tid_no, false).path)
            };
        }
    }

    if layer.extra.contains_key("MODE") {
        mark_param_unimplemented(layer, "gfx.blend.unsupported");
    } else {
        match layer.blend.confidence() {
            BlendConfidence::Unverified => mark_param_unimplemented(layer, "gfx.blend.unverified"),
            BlendConfidence::Unimplemented => mark_param_unimplemented(layer, "gfx.blend.unsupported"),
            _ => {}
        }
    }

    if affine_touched && !effect_fields_before && layer.transform.affine.has_unimplemented_effect_fields() {
        diags.push(error::recoverable(
            error::code::AFFINE_EFFECT_UNVERIFIED,
            "affine geometry is implemented; this layer carries main-window/filter fields (rz/ex/ey/sd/md/F), so ordinary draws are no-ops",
        ));
    }
    if layer.mask.is_some() {}

    resolve_layer_size(layer, sx, sy, is_group, copy_rect, &mut diags);

    layer.refresh_status();
    diags
}
