use crate::layer::EngineValue;

pub(super) fn esc_str(out: &mut String, s: &str) {
    yu_format::json::write_string(out, s);
}

pub(super) fn esc_bytes(out: &mut String, b: &[u8]) {
    yu_model::json::push_json_bytes(out, b);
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
