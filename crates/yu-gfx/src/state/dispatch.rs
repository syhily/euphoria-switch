mod gfx_state;

use super::*;

pub(super) fn trace_domain_call(
    domain: Domain,
    name: &str,
    args: &[ArgValue],
    frame: u64,
    call: Option<(u32, u32)>,
) {
    if !gfx_cmd_trace() || !matches!(domain, Domain::Graphics | Domain::Window | Domain::Movie) {
        return;
    }
    let (sid, pc) = call.map_or((-1, -1), |(sid, pc)| (i64::from(sid), i64::from(pc)));
    let mut line = String::with_capacity(64 + args.len() * 16);
    use std::fmt::Write as _;
    let _ = write!(line, "[gfxcmd] f={frame} s={sid} pc={pc} {name}");
    for a in args {
        let _ = match &a.value {
            Value::Int(v) => write!(line, " {}:{v}", a.slot),
            Value::Float(v) => write!(line, " {}:{v}", a.slot),

            Value::Str(bytes) => {
                write!(line, " {}:{}", a.slot, String::from_utf8_lossy(bytes))
            }
        };
    }
    eprintln!("{line}");
}

pub fn alias_legacy_layer_names(
    names: Vec<Option<std::rc::Rc<str>>>,
) -> Vec<Option<std::rc::Rc<str>>> {
    let has = |target: &str| names.iter().flatten().any(|n| &**n == target);
    let idno = has("IDNO");
    let tidno = has("TIDNO");
    names
        .into_iter()
        .map(|slot| {
            slot.map(|name| {
                let mapped = match &*name {
                    "NO" if !idno => Some("IDNO"),
                    "NO2" if !idno => Some("IDNO2"),
                    "NO3" if !idno => Some("IDNO3"),
                    "TNO" if !tidno => Some("TIDNO"),
                    _ => None,
                };
                mapped.map_or(name, std::rc::Rc::from)
            })
        })
        .collect()
}

pub(super) fn note_at(existing: &mut error::FrameDiag, script: &str, pc: u32, cmd: &str) {
    if existing
        .at
        .iter()
        .any(|a| a.pc == pc && a.script == script && a.cmd.as_deref() == Some(cmd))
    {
        return;
    }
    existing.push_at(&error::DiagAt {
        script: script.to_string(),
        pc,
        cmd: Some(cmd.to_string()),
    });
}

pub fn arg_type_diag(command: &str, name: &str, expected: &str) -> Diag {
    error::recoverable(
        error::code::ARG_TYPE,
        format!("{command}[{name}] expects {expected}"),
    )
}

pub fn mark_param_unimplemented(layer: &mut Layer, reason: &'static str) {
    if matches!(layer.param_status, LayerStatus::Executable) {
        layer.param_status = LayerStatus::Unimplemented(reason);
        layer.refresh_status();
    }
}
