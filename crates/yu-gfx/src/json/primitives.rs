use crate::layer::EngineValue;
pub(super) fn esc_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

pub(super) fn esc_bytes(out: &mut String, b: &[u8]) {
    out.push('"');
    for &x in b {
        match x {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            b'\n' => out.push_str("\\n"),
            0x20..=0x7e => out.push(x as char),
            _ => out.push_str(&format!("\\u{:04x}", x)),
        }
    }
    out.push('"');
}

pub fn fmt_f64(v: f64) -> String {
    if !v.is_finite() {
        return "null".to_string();
    }
    if v == 0.0 {
        return if v.is_sign_negative() {
            "-0.0".to_string()
        } else {
            "0.0".to_string()
        };
    }
    if v.fract() == 0.0 && v.abs() < 1e16 {
        format!("{v:.1}")
    } else {
        format!("{v:?}")
    }
}

pub(super) fn engine_value(out: &mut String, v: &EngineValue) {
    match v {
        EngineValue::Int(i) => {
            out.push_str("{\"t\":\"int\",\"v\":");
            out.push_str(&i.to_string());
            out.push('}');
        }
        EngineValue::Float(f) => {
            out.push_str("{\"t\":\"flt\",\"v\":");
            out.push_str(&fmt_f64(*f));
            out.push('}');
        }
        EngineValue::Str(b) => {
            out.push_str("{\"t\":\"str\",\"v\":");
            esc_bytes(out, b);
            out.push('}');
        }
    }
}

pub(super) fn opt_i64(out: &mut String, v: Option<i64>) {
    match v {
        Some(n) => out.push_str(&n.to_string()),
        None => out.push_str("null"),
    }
}

pub(super) fn opt_f64(out: &mut String, v: Option<f64>) {
    match v {
        Some(n) => out.push_str(&n.to_string()),
        None => out.push_str("null"),
    }
}
