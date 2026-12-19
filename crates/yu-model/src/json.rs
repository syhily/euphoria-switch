mod event;

pub use event::event_line;

use crate::event::ArgValue;
use crate::event::Domain;
use crate::event::JumpKind;
use crate::event::VmEvent;
use crate::value::Value;

pub fn esc_str(out: &mut String, s: &str) {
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

pub fn push_json_bytes(out: &mut String, b: &[u8]) {
    esc_bytes(out, b)
}

fn esc_bytes(out: &mut String, b: &[u8]) {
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
    if v.is_nan() {
        "NaN".to_string()
    } else if v.is_infinite() {
        if v > 0.0 {
            "Infinity".to_string()
        } else {
            "-Infinity".to_string()
        }
    } else if v == 0.0 {
        "0.0".to_string()
    } else {
        format!("{v:?}")
    }
}

fn write_value(out: &mut String, v: &Value) {
    match v {
        Value::Int(i) => {
            out.push_str("{\"t\":\"int\",\"v\":");
            out.push_str(&i.to_string());
            out.push('}');
        }
        Value::Float(f) => {
            out.push_str("{\"t\":\"flt\",\"v\":");
            out.push_str(&fmt_f64(*f));
            out.push('}');
        }
        Value::Str(b) => {
            out.push_str("{\"t\":\"str\",\"v\":");
            esc_bytes(out, b);
            out.push('}');
        }
    }
}

fn write_args(out: &mut String, args: &[ArgValue]) {
    out.push('[');
    for (i, a) in args.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"slot\":");
        out.push_str(&a.slot.to_string());
        out.push_str(",\"value\":");
        write_value(out, &a.value);
        if a.offset {
            out.push_str(",\"offset\":true");
        }
        if a.compound != 0 {
            out.push_str(",\"compound\":");
            out.push_str(&a.compound.to_string());
        }
        if let Some(reference) = &a.reference {
            out.push_str(",\"reference\":");
            esc_str(out, &reference.display());
        }
        out.push('}');
    }
    out.push(']');
}

pub fn args_json(args: &[ArgValue]) -> String {
    let mut out = String::new();
    write_args(&mut out, args);
    out
}

pub fn value_json(v: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, v);
    out
}

fn kind_str(k: JumpKind) -> &'static str {
    k.as_str()
}

fn domain_str(d: Domain) -> &'static str {
    d.as_str()
}

pub fn to_jsonl(events: &[VmEvent]) -> String {
    let mut out = String::new();
    for ev in events {
        out.push_str(&event_line(ev));
        out.push('\n');
    }
    out
}
