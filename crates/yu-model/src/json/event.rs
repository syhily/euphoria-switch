use crate::event::VmEvent;
use crate::json::domain_str;
use crate::json::esc_bytes;
use crate::json::esc_str;
use crate::json::kind_str;
use crate::json::write_args;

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
            script, pc, name, args, ..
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
            task, frames, time_ms, ..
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
