use super::*;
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

    let kw_int = |v: &EngineValue| -> Option<i64> {
        match v {
            EngineValue::Int(i) => Some(*i),
            EngineValue::Float(f) => Some(trunc_f64_to_i64(*f)),
            EngineValue::Str(_) => None,
        }
    };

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
            "E" => match kw_int(value) {
                Some(n) => layer.set_pending_visible(n != 0),
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `E` expects an integer",
                )),
            },
            "A" => match kw_int(value) {
                Some(n) => layer.set_pending_alpha(n, *offset),
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `A` expects an integer",
                )),
            },

            "X" => match kw_int(value) {
                Some(n) => {
                    let v = n as f64;
                    layer.transform.x = if *offset { layer.transform.x + v } else { v };
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `X` expects a number",
                )),
            },
            "Y" => match kw_int(value) {
                Some(n) => {
                    let v = n as f64;
                    layer.transform.y = if *offset { layer.transform.y + v } else { v };
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `Y` expects a number",
                )),
            },
            "Z" => match kw_int(value) {
                Some(n) => {
                    layer.z = if *offset { layer.z + n } else { n };
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `Z` expects a number",
                )),
            },
            "SX" => sx = kw_int(value),
            "SY" => sy = kw_int(value),

            "TEX" => match kw_int(value) {
                Some(n) => {
                    layer
                        .extra
                        .insert(std::rc::Rc::from("TEX"), EngineValue::Int(n));
                    layer.tex = n;
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `TEX` expects an integer",
                )),
            },
            "MODE" => match kw_int(value) {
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
                        layer
                            .extra
                            .insert(std::rc::Rc::from("MODE"), EngineValue::Int(n));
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
            },
            "T" | "TA" => {
                let Some(n) = kw_int(value) else {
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

            "TIDNO" => match kw_int(value) {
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

            "FX" => match kw_int(value) {
                Some(n) => {
                    affine_touched = true;
                    let v = n as f64 / 100.0;
                    layer.transform.x = if *offset { layer.transform.x + v } else { v }
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `FX` expects a number",
                )),
            },
            "FY" => match kw_int(value) {
                Some(n) => {
                    affine_touched = true;
                    let v = n as f64 / 100.0;
                    layer.transform.y = if *offset { layer.transform.y + v } else { v }
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `FY` expects a number",
                )),
            },

            "FBX" | "FBY" | "FCX" | "FCY" | "FEX" | "FEY" | "FEZ" | "FRX" | "FRY" | "FRZ" => {
                let Some(v) = kw_int(value).map(|n| n as f64) else {
                    diags.push(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("argument `{name}` expects a number"),
                    ));
                    continue;
                };
                let Some(slot) = affine_slot(&mut layer.transform.affine, name) else {
                    diags.push(error::recoverable(
                        error::code::PARAM_NONVISUAL,
                        format!("argument `{name}` has no matching affine field"),
                    ));
                    continue;
                };
                affine_touched = true;
                *slot = if *offset { *slot + v } else { v };
            }
            "FSD" | "FMD" | "FQU" | "F" => {
                let Some(n) = kw_int(value) else {
                    diags.push(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("argument `{name}` expects an integer"),
                    ));
                    continue;
                };

                affine_touched = true;
                let a = &mut layer.transform.affine;
                match &**name {
                    "FSD" => {
                        let v = n as i32;
                        a.sd = if *offset { a.sd.wrapping_add(v) } else { v };
                    }
                    "FMD" => {
                        let v = n as i32;
                        a.md = if *offset { a.md.wrapping_add(v) } else { v };
                    }

                    "FQU" => a.qu = n as i8,
                    _ => {
                        let v = n as i16;
                        a.flags = if *offset { a.flags.wrapping_add(v) } else { v };
                    }
                }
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
            BlendConfidence::Unimplemented => {
                mark_param_unimplemented(layer, "gfx.blend.unsupported")
            }
            _ => {}
        }
    }

    if affine_touched
        && !effect_fields_before
        && layer.transform.affine.has_unimplemented_effect_fields()
    {
        diags.push(error::recoverable(
            error::code::AFFINE_EFFECT_UNVERIFIED,
            "affine geometry is implemented; this layer carries main-window/filter fields (rz/ex/ey/sd/md/F), so ordinary draws are no-ops",
        ));
    }
    if layer.mask.is_some() {}

    if is_group {
        let current = layer.group_size();
        let sx = sx.or(current.map(|s| i64::from(s.width)));
        let sy = sy.or(current.map(|s| i64::from(s.height)));
        if let (Some(sx), Some(sy)) = (sx, sy) {
            match (u32::try_from(sx), u32::try_from(sy)) {
                (Ok(w), Ok(h)) => {
                    layer.kind = LayerKind::Group {
                        size: Some(SizeU32 {
                            width: w,
                            height: h,
                        }),
                    };
                }
                _ => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    format!("layer group SX={sx} SY={sy} exceeds u32"),
                )),
            }
        }
    } else {
        if let Some(v) = sx {
            layer
                .extra
                .insert(std::rc::Rc::from("SX"), EngineValue::Int(v));
        }
        if let Some(v) = sy {
            layer
                .extra
                .insert(std::rc::Rc::from("SY"), EngineValue::Int(v));
        }

        let current = if sx.is_some() || sy.is_some() {
            copy_rect.unwrap_or_else(|| layer.image_size())
        } else {
            None
        };
        let w = sx.or_else(|| current.map(|s| i64::from(s.width)));
        let h = sy.or_else(|| current.map(|s| i64::from(s.height)));
        match (w, h) {
            (Some(w), Some(h)) => match (u32::try_from(w), u32::try_from(h)) {
                (Ok(w), Ok(h)) => {
                    layer.kind = LayerKind::Image {
                        size: Some(SizeU32 {
                            width: w,
                            height: h,
                        }),
                    };

                    layer.display_rect = None;
                }
                _ => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    format!("image layer SX={w} SY={h} exceeds u32"),
                )),
            },
            (Some(w), None) | (None, Some(w)) => {
                let other = 1i64;
                let (w, h) = if h.is_none() { (w, other) } else { (other, w) };
                match (u32::try_from(w), u32::try_from(h)) {
                    (Ok(w), Ok(h)) => {
                        layer.kind = LayerKind::Image {
                            size: Some(SizeU32 {
                                width: w,
                                height: h,
                            }),
                        };

                        layer.display_rect = None;
                        diags.push(error::recoverable(
                            error::code::IMAGE_SIZE_UNSUPPORTED,
                            "image layer given only one of SX/SY: the missing axis defaults to 1 per the engine layer constructor",
                        ));
                    }
                    _ => diags.push(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("image layer SX={w} SY={h} exceeds u32"),
                    )),
                }
            }
            (None, None) => {}
        }
    }
    layer.refresh_status();
    diags
}
