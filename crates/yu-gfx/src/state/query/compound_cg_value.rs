use super::*;

pub fn compound_cg_value(layer: &Layer, name: &str, rhs: &EngineValue, op: u8) -> EngineValue {
    let int_rhs = || match rhs {
        EngineValue::Int(n) => Some(*n),
        EngineValue::Float(f) => Some(trunc_f64_to_i64(*f)),
        EngineValue::Str(_) => None,
    };
    let float_rhs = || match rhs {
        EngineValue::Int(n) => Some(*n as f64),
        EngineValue::Float(f) => Some(*f),
        EngineValue::Str(_) => None,
    };
    let transition = layer.transition.as_ref();
    let affine = &layer.transform.affine;
    match name {
        "E" => int_rhs().map(|n| EngineValue::Int(compound_int(i64::from(layer.visible), n, op))),
        "A" => int_rhs().map(|n| EngineValue::Int(compound_int(i64::from(layer.alpha), n, op))),
        "X" => int_rhs()
            .map(|n| EngineValue::Int(compound_int(trunc_f64_to_i64(layer.transform.x), n, op))),
        "Y" => int_rhs()
            .map(|n| EngineValue::Int(compound_int(trunc_f64_to_i64(layer.transform.y), n, op))),
        "Z" => int_rhs().map(|n| EngineValue::Int(compound_int(layer.z, n, op))),
        "SX" | "SY" => int_rhs().map(|n| {
            let size = layer.image_size().unwrap_or(SizeU32 {
                width: 0,
                height: 0,
            });
            let old = if name == "SX" {
                size.width
            } else {
                size.height
            };
            EngineValue::Int(compound_int(i64::from(old), n, op))
        }),
        "TEX" => int_rhs().map(|n| EngineValue::Int(compound_int(layer.tex, n, op))),
        "MODE" => {
            int_rhs().map(|n| EngineValue::Int(compound_int(i64::from(layer.blend.code()), n, op)))
        }
        "T" | "TA" => int_rhs().map(|n| {
            let old = transition.map_or(0, |t| if name == "T" { t.t } else { t.ta });
            EngineValue::Int(compound_int(i64::from(old), n, op))
        }),
        "TIDNO" => int_rhs().map(|n| {
            let old = transition.and_then(|t| t.tid_no).unwrap_or(0);
            EngineValue::Int(compound_int(old, n, op))
        }),
        "FX" => float_rhs()
            .map(|n| EngineValue::Float(compound_float(layer.transform.x, n / 100.0, op) * 100.0)),
        "FY" => float_rhs()
            .map(|n| EngineValue::Float(compound_float(layer.transform.y, n / 100.0, op) * 100.0)),
        "FBX" | "FBY" | "FCX" | "FCY" | "FEX" | "FEY" | "FEZ" | "FRX" | "FRY" | "FRZ" => {
            float_rhs().map(|n| {
                let old = match name {
                    "FBX" => affine.bx,
                    "FBY" => affine.by,
                    "FCX" => affine.cx,
                    "FCY" => affine.cy,
                    "FEX" => affine.ex,
                    "FEY" => affine.ey,
                    "FEZ" => affine.ez,
                    "FRX" => affine.rx,
                    "FRY" => affine.ry,
                    _ => affine.rz,
                };
                EngineValue::Float(compound_float(old, n, op))
            })
        }
        "FSD" => int_rhs().map(|n| EngineValue::Int(compound_int(i64::from(affine.sd), n, op))),
        "FMD" => int_rhs().map(|n| EngineValue::Int(compound_int(i64::from(affine.md), n, op))),
        "FQU" => int_rhs().map(|n| EngineValue::Int(compound_int(i64::from(affine.qu), n, op))),
        "F" => int_rhs().map(|n| EngineValue::Int(compound_int(i64::from(affine.flags), n, op))),
        _ => int_rhs().map(|n| {
            let old = layer
                .extra
                .get(name)
                .and_then(EngineValue::as_int)
                .unwrap_or(0);
            EngineValue::Int(compound_int(old, n, op))
        }),
    }
    .unwrap_or_else(|| rhs.clone())
}
