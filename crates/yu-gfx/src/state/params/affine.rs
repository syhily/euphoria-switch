use yu_diag::Diag;

use crate::error;
use crate::layer::EngineValue;
use crate::layer::Layer;
use crate::state::cg::affine_slot;
use crate::state::params::keyword_int;

pub(super) fn apply_affine_param(
    layer: &mut Layer,
    name: &str,
    value: &EngineValue,
    offset: bool,
    diags: &mut Vec<Diag>,
) -> bool {
    match name {
        "FX" => match keyword_int(value) {
            Some(n) => {
                let v = n as f64 / 100.0;
                layer.transform.x = if offset { layer.transform.x + v } else { v }
            }
            None => diags.push(error::recoverable(
                error::code::ARG_TYPE,
                "argument `FX` expects a number",
            )),
        },
        "FY" => match keyword_int(value) {
            Some(n) => {
                let v = n as f64 / 100.0;
                layer.transform.y = if offset { layer.transform.y + v } else { v }
            }
            None => diags.push(error::recoverable(
                error::code::ARG_TYPE,
                "argument `FY` expects a number",
            )),
        },

        "FBX" | "FBY" | "FCX" | "FCY" | "FEX" | "FEY" | "FEZ" | "FRX" | "FRY" | "FRZ" => {
            let Some(v) = keyword_int(value).map(|n| n as f64) else {
                diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    format!("argument `{name}` expects a number"),
                ));
                return false;
            };
            let Some(slot) = affine_slot(&mut layer.transform.affine, name) else {
                diags.push(error::recoverable(
                    error::code::PARAM_NONVISUAL,
                    format!("argument `{name}` has no matching affine field"),
                ));
                return false;
            };
            *slot = if offset { *slot + v } else { v };
        }
        "FSD" | "FMD" | "FQU" | "F" => {
            let Some(n) = keyword_int(value) else {
                diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    format!("argument `{name}` expects an integer"),
                ));
                return false;
            };

            let a = &mut layer.transform.affine;
            match name {
                "FSD" => {
                    let v = n as i32;
                    a.sd = if offset { a.sd.wrapping_add(v) } else { v };
                }
                "FMD" => {
                    let v = n as i32;
                    a.md = if offset { a.md.wrapping_add(v) } else { v };
                }

                "FQU" => a.qu = n as i8,
                _ => {
                    let v = n as i16;
                    a.flags = if offset { a.flags.wrapping_add(v) } else { v };
                }
            }
        }
        other => unreachable!("non-affine parameter `{other}`"),
    }
    true
}
