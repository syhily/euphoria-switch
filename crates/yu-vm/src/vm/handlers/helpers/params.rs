use yu_diag::Boundary;

use crate::code;
use crate::diag;
use crate::value::Value;
use crate::value::VarRef;
use crate::value::VarSpace;
use crate::vm::CmdWindow;
use crate::vm::VmError;
pub(crate) fn checked_param_index(
    n: usize,
    opcode: u8,
    slot: u8,
    vm: &crate::vm::Vm,
    command: &str,
) -> Result<usize, VmError> {
    if (1..=16).contains(&n) {
        return Ok(n - 1);
    }
    let pname = vm.param_name(opcode, slot).unwrap_or_default();

    param_slot_index(&pname, slot, command)
}

pub(crate) fn param_slot_index(name: &str, slot: u8, command: &str) -> Result<usize, VmError> {
    let n = param_index_of(name).unwrap_or(1);
    if !(1..=16).contains(&n) {
        return Err(diag::fatal(
            code::rt::CMD_WINDOWS,
            Boundary::Script,
            format!(
                "{command} argument `{name}` (slot {slot}) number {n} outside 1..16 (project ysc table anomaly; DIV-RT-034)"
            ),
        )
        .into());
    }
    Ok(n - 1)
}

pub(crate) fn param_index_of(name: &str) -> Option<usize> {
    let digits: String = name
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    if digits.is_empty() {
        Some(1)
    } else {
        digits.parse().ok()
    }
}

pub fn compose_window_arg(comp: u16, value: Value) -> (Value, bool) {
    let value = if comp == 2 {
        match value {
            Value::Int(n) => Value::Int(n.wrapping_neg()),
            Value::Float(f) => Value::Float(-f),
            other => other,
        }
    } else {
        value
    };
    (value, matches!(comp, 1 | 2))
}

#[allow(dead_code)]
pub(crate) fn coerce_param(name: &str, v: Value) -> Value {
    if name.starts_with("PFLT") || name.starts_with("RFLT") {
        Value::Float(v.as_f64().unwrap_or(0.0))
    } else if name.starts_with("PSTR") || name.starts_with("RSTR") {
        match v {
            Value::Str(_) => v,
            other => Value::Str(other.to_event_repr().into_bytes()),
        }
    } else if name.starts_with("PINT") || name.starts_with("RINT") {
        Value::Int(v.as_int().unwrap_or_else(|| v.as_f64().unwrap_or(0.0) as i64))
    } else {
        v
    }
}

pub fn compound(code: u8, cur: &Value, rhs: &Value) -> Result<Value, yu_diag::Diag> {
    let converted;
    let rhs = match (cur, rhs) {
        (Value::Int(_), Value::Float(f)) => {
            converted = Value::Int(crate::value::trunc_f64_to_i64(*f));
            &converted
        }
        _ => rhs,
    };
    Ok(match code {
        0 => rhs.clone(),
        1 => cur.add(rhs)?,
        2 => cur.sub(rhs)?,
        3 => cur.mul(rhs)?,
        4 | 5 => compound_div_rem(code, cur, rhs)?,
        6 | 7 | 8 => compound_bitwise(code, cur, rhs)?,
        other => {
            return Err(diag::fatal(
                code::rt::CMD_SLOT,
                Boundary::Script,
                format!("LET compound-assign code {other} exceeds the corpus-observed range 0..8"),
            ));
        }
    })
}

pub(super) fn compound_div_rem(code: u8, cur: &Value, rhs: &Value) -> Result<Value, yu_diag::Diag> {
    match (cur, rhs) {
        (Value::Int(c), Value::Int(r)) => {
            if *r == 0 {
                Ok(cur.clone())
            } else if code == 4 {
                Ok(Value::Int(c.wrapping_div(*r)))
            } else {
                Ok(Value::Int(c.wrapping_rem(*r)))
            }
        }
        (Value::Float(c), other) => {
            let Some(r) = other.as_f64() else {
                return if code == 4 { cur.div(other) } else { cur.rem(other) };
            };
            if r == 0.0 {
                return Ok(cur.clone());
            }
            if code == 4 {
                Ok(Value::Float(c / r))
            } else {
                let (a, b) = (crate::value::trunc_f64_to_i64(*c), crate::value::trunc_f64_to_i64(r));

                if b == 0 {
                    return Ok(cur.clone());
                }
                Ok(Value::Float(a.wrapping_rem(b) as f64))
            }
        }
        _ if code == 4 => cur.div(rhs),
        _ => cur.rem(rhs),
    }
}

pub(super) fn compound_bitwise(code: u8, cur: &Value, rhs: &Value) -> Result<Value, yu_diag::Diag> {
    if let Value::Float(c) = cur {
        if let Some(r) = rhs.as_f64() {
            let (a, b) = (crate::value::trunc_f64_to_i64(*c), crate::value::trunc_f64_to_i64(r));
            let v = match code {
                6 => a & b,
                7 => a | b,
                _ => a ^ b,
            };
            return Ok(Value::Float(v as f64));
        }
    }
    match code {
        6 => cur.bitand(rhs),
        7 => cur.bitor(rhs),
        _ => cur.bitxor(rhs),
    }
}

pub(crate) fn target_var(w: &CmdWindow) -> Result<VarRef, yu_diag::Diag> {
    let decoded;
    let instrs: &[crate::expr::RawInstr] = match &w.instrs {
        Some(instrs) => instrs,
        None => {
            decoded = crate::expr::decode(&w.payload)?;
            &decoded
        }
    };
    let first = instrs
        .iter()
        .find(|i| matches!(i.op, 0x48 | 0x56 | 0x76))
        .ok_or_else(|| {
            diag::fatal(
                code::rt::EXPR_MALFORMED,
                Boundary::Script,
                "the declare window has no variable reference",
            )
        })?;
    if first.payload.len() != 3 {
        return Err(diag::fatal(
            code::rt::EXPR_MALFORMED,
            Boundary::Script,
            "the variable reference payload is not 3 bytes",
        ));
    }
    Ok(VarRef::new(
        VarSpace::from_prefix(first.payload[0]),
        u16::from_le_bytes([first.payload[1], first.payload[2]]),
    ))
}

pub(crate) fn button_family_rest(name: &str) -> Option<&str> {
    let rest = name.strip_prefix("_KEY_").or_else(|| name.strip_prefix("_MOUSE_"))?;
    let excluded = matches!(rest, "LAST" | "X" | "Y")
        || rest
            .strip_suffix(['0', '1', '2', '3'])
            .map(|base| matches!(base, "X" | "Y"))
            .unwrap_or(false)
        || rest.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(true);
    (!excluded).then_some(rest)
}
