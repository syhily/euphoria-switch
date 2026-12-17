use crate::event::{ArgValue, Domain, JumpKind, VmEvent};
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

/// A JSON string literal for raw engine bytes: `"` `\` and `\n` escaped, 0x20..=0x7e as
/// is, every other byte as `\u00XX` (one escape per byte, so the literal is byte-exact).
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

/// A JSON array of evaluated arguments, the trace's `args` shape (`{"slot", "value"}`).
pub fn args_json(args: &[ArgValue]) -> String {
    let mut out = String::new();
    write_args(&mut out, args);
    out
}

/// A JSON object for one engine value, the trace's `value` shape (`{"t", "v"}`).
pub fn value_json(v: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, v);
    out
}

pub fn event_line(ev: &VmEvent) -> String {
    let mut o = String::new();
    o.push_str("{\"frame\":");
    o.push_str(&ev.frame().to_string());
    o.push_str(",\"sub\":");
    esc_str(&mut o, ev.sub());
    o.push_str(",\"kind\":");
    esc_str(&mut o, ev.kind());
    match ev {
        VmEvent::FrameStart { .. } | VmEvent::FrameEnd { .. } => {}
        VmEvent::Command {
            script,
            pc,
            name,
            args,
            ..
        } => {
            o.push_str(",\"script\":");
            o.push_str(&script.to_string());
            o.push_str(",\"pc\":");
            o.push_str(&pc.to_string());
            o.push_str(",\"name\":");
            esc_str(&mut o, name);
            o.push_str(",\"args\":");
            write_args(&mut o, args);
        }
        VmEvent::CommandState {
            script,
            pc,
            name,
            task,
            wait_frames,
            deadline_ms,
            priority,
            enabled,
            active,
            finished,
            task_order,
            if_depth,
            loop_depth,
            gosub_depth,
            now_ms,
            store_slots,
            store_generation,
            store_fingerprint,
            ..
        } => {
            o.push_str(",\"script\":");
            o.push_str(&script.to_string());
            o.push_str(",\"pc\":");
            o.push_str(&pc.to_string());
            o.push_str(",\"name\":");
            esc_str(&mut o, name);
            o.push_str(",\"task\":");
            esc_str(&mut o, task);
            o.push_str(",\"wait_frames\":");
            o.push_str(&wait_frames.to_string());
            o.push_str(",\"deadline_ms\":");
            match deadline_ms {
                Some(value) => o.push_str(&value.to_string()),
                None => o.push_str("null"),
            }
            o.push_str(",\"priority\":");
            o.push_str(&priority.to_string());
            o.push_str(",\"enabled\":");
            o.push_str(if *enabled { "true" } else { "false" });
            o.push_str(",\"active\":");
            o.push_str(if *active { "true" } else { "false" });
            o.push_str(",\"finished\":");
            o.push_str(if *finished { "true" } else { "false" });
            o.push_str(",\"task_order\":[");
            for (index, id) in task_order.iter().enumerate() {
                if index != 0 {
                    o.push(',');
                }
                esc_str(&mut o, id);
            }
            o.push_str("],\"if_depth\":");
            o.push_str(&if_depth.to_string());
            o.push_str(",\"loop_depth\":");
            o.push_str(&loop_depth.to_string());
            o.push_str(",\"gosub_depth\":");
            o.push_str(&gosub_depth.to_string());
            o.push_str(",\"now_ms\":");
            o.push_str(&now_ms.to_string());
            o.push_str(",\"store_slots\":");
            o.push_str(&store_slots.to_string());
            o.push_str(",\"store_generation\":");
            o.push_str(&store_generation.to_string());
            o.push_str(",\"store_fingerprint\":");
            esc_str(&mut o, store_fingerprint);
        }
        VmEvent::Jump {
            script,
            pc,
            to_pc,
            to_script,
            kind,
            ..
        } => {
            o.push_str(",\"script\":");
            o.push_str(&script.to_string());
            o.push_str(",\"pc\":");
            o.push_str(&pc.to_string());
            o.push_str(",\"to_script\":");
            o.push_str(&to_script.to_string());
            o.push_str(",\"to_pc\":");
            o.push_str(&to_pc.to_string());
            o.push_str(",\"jump\":");
            esc_str(&mut o, kind_str(*kind));
        }
        VmEvent::TaskSpawn {
            id,
            script,
            pc,
            enabled,
            main,
            ..
        } => {
            o.push_str(",\"id\":");
            esc_str(&mut o, id);
            o.push_str(",\"script\":");
            o.push_str(&script.to_string());
            o.push_str(",\"pc\":");
            o.push_str(&pc.to_string());
            o.push_str(",\"enabled\":");
            o.push_str(if *enabled { "true" } else { "false" });
            o.push_str(",\"main\":");
            o.push_str(if *main { "true" } else { "false" });
        }
        VmEvent::TaskFinish { id, .. } => {
            o.push_str(",\"id\":");
            esc_str(&mut o, id);
        }
        VmEvent::Wait {
            task,
            frames,
            time_ms,
            ..
        } => {
            o.push_str(",\"task\":");
            esc_str(&mut o, task);
            o.push_str(",\"frames\":");
            match frames {
                Some(n) => o.push_str(&n.to_string()),
                None => o.push_str("null"),
            }
            o.push_str(",\"time_ms\":");
            match time_ms {
                Some(n) => o.push_str(&n.to_string()),
                None => o.push_str("null"),
            }
        }
        VmEvent::Text { id, bytes, .. } => {
            o.push_str(",\"id\":");

            esc_bytes(&mut o, id);
            o.push_str(",\"bytes\":");
            esc_bytes(&mut o, bytes);
        }
        VmEvent::ReturnCode { line, .. } => {
            o.push_str(",\"line\":");
            o.push_str(&line.to_string());
        }
        VmEvent::Fps { fps, skip, .. } => {
            o.push_str(",\"fps\":");
            o.push_str(&fps.to_string());
            o.push_str(",\"skip\":");
            o.push_str(if *skip { "true" } else { "false" });
        }
        VmEvent::SystemCall { name, args, .. } => {
            o.push_str(",\"name\":");
            esc_str(&mut o, name);
            o.push_str(",\"args\":");
            write_args(&mut o, args);
        }
        VmEvent::DomainCall {
            domain,
            name,
            args,
            script,
            pc,
            ..
        } => {
            o.push_str(",\"domain\":");
            esc_str(&mut o, domain_str(*domain));
            o.push_str(",\"name\":");
            esc_str(&mut o, name);
            o.push_str(",\"args\":");
            write_args(&mut o, args);
            if let Some(script) = script {
                o.push_str(&format!(",\"script\":{script}"));
            }
            if let Some(pc) = pc {
                o.push_str(&format!(",\"pc\":{pc}"));
            }
        }
        VmEvent::End { restart, .. } => {
            o.push_str(",\"restart\":");
            o.push_str(if *restart { "true" } else { "false" });
        }
        VmEvent::Diag { code, detail, .. } => {
            o.push_str(",\"code\":");
            esc_str(&mut o, code);
            o.push_str(",\"detail\":");
            esc_str(&mut o, detail);
        }
    }
    o.push('}');
    o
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{ArgValue, VmEvent};
    use crate::value::Value;

    #[test]
    fn stable_line_for_command() {
        let ev = VmEvent::Command {
            frame: 3,
            script: 7,
            pc: 12,
            name: "LET".to_string(),
            args: vec![
                ArgValue::new(0, Value::Int(1)),
                ArgValue::new(1, Value::Str(b"abc".to_vec())),
            ],
        };
        assert_eq!(
            event_line(&ev),
            "{\"frame\":3,\"sub\":\"vm\",\"kind\":\"command\",\"script\":7,\"pc\":12,\
             \"name\":\"LET\",\"args\":[{\"slot\":0,\"value\":{\"t\":\"int\",\"v\":1}},\
             {\"slot\":1,\"value\":{\"t\":\"str\",\"v\":\"abc\"}}]}"
        );
    }

    #[test]
    fn stable_line_for_command_state() {
        let ev = VmEvent::CommandState {
            frame: 1,
            script: 7,
            pc: 9,
            name: "GOSUB".to_string(),
            task: "SYSTEM".to_string(),
            wait_frames: 0,
            deadline_ms: None,
            priority: 100,
            enabled: true,
            active: true,
            finished: false,
            task_order: vec!["SYSTEM".to_string()],
            if_depth: 0,
            loop_depth: 0,
            gosub_depth: 1,
            now_ms: 0,
            store_slots: 193,
            store_generation: 193,
            store_fingerprint: "ab".repeat(32),
        };
        assert_eq!(
            event_line(&ev),
            "{\"frame\":1,\"sub\":\"vm\",\"kind\":\"command_state\",\"script\":7,\"pc\":9,\
             \"name\":\"GOSUB\",\"task\":\"SYSTEM\",\"wait_frames\":0,\"deadline_ms\":null,\
             \"priority\":100,\"enabled\":true,\"active\":true,\"finished\":false,\
             \"task_order\":[\"SYSTEM\"],\"if_depth\":0,\"loop_depth\":0,\"gosub_depth\":1,\
             \"now_ms\":0,\"store_slots\":193,\"store_generation\":193,\
             \"store_fingerprint\":\"abababababababababababababababababababababababababababababababab\"}"
        );
    }

    #[test]
    fn jsonl_is_newline_terminated() {
        let s = to_jsonl(&[VmEvent::End {
            frame: 0,
            restart: false,
        }]);
        assert!(s.ends_with('\n'));
        assert_eq!(s.matches('\n').count(), 1);
    }
}
