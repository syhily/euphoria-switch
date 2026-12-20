use std::fmt::Write;

use crate::vm::LabelTarget;
use crate::vm::plan::aot::Sink;
use crate::vm::plan::aot::Statement;

pub fn emit_links(
    code: &mut String,
    selected: &[(u64, u32, usize, Vec<Statement>)],
    control_ends: &std::collections::BTreeMap<(u32, usize), usize>,
    return_sites: &std::collections::BTreeMap<u32, std::collections::BTreeSet<usize>>,
    call_targets: &std::collections::BTreeMap<(u32, usize), LabelTarget>,
) -> std::collections::BTreeMap<(u32, usize), Vec<usize>> {
    use std::collections::BTreeMap;

    const MAX_DEPTH: usize = 12;
    const MIN_LINK_SCORE: u64 = 5_000;
    let entry_ops: BTreeMap<_, _> = selected
        .iter()
        .map(|(_, id, pc, body)| ((*id, *pc), body[0].opcode))
        .collect();
    let mut depths = BTreeMap::new();
    let mut links = BTreeMap::new();
    for (score, id, pc, body) in selected.iter().rev() {
        if *score < MIN_LINK_SCORE {
            continue;
        }
        let Some(last) = body.last() else { continue };
        let next = pc + body.len();
        let is_return = matches!(last.sink, Sink::Return(..));
        let is_call = matches!(last.sink, Sink::Call(..));
        let mut targets = vec![next];
        match last.sink {
            Sink::Branch(alt, end, fused) => {
                let otherwise = if alt != 0 {
                    alt
                } else {
                    end.saturating_add(u32::from(fused != 0))
                };
                targets.push(otherwise as usize);
            }
            Sink::Else(alt) => targets.push(if alt != 0 {
                alt as usize
            } else {
                control_ends.get(&(*id, pc + body.len() - 1)).copied().unwrap_or(0)
            }),
            Sink::Blend => {
                targets.clear();
                if let Some(&end) = control_ends.get(&(*id, pc + body.len() - 1)) {
                    targets.push(end);
                }
            }
            Sink::Call(..) => {
                targets.clear();
                if let Some(target) = call_targets.get(&(*id, *pc))
                    && target.script_id == *id
                {
                    targets.push(target.pc as usize);
                }
            }
            Sink::Return(..) => {
                targets.clear();
                if let Some(sites) = return_sites.get(id) {
                    targets.extend(sites.iter().copied());
                }
            }
            Sink::Declare(..)
            | Sink::Assign(..)
            | Sink::Array(..)
            | Sink::StrArray { .. }
            | Sink::Shift(..)
            | Sink::DeclareFloat(..)
            | Sink::StrLit { .. }
            | Sink::StrVar { .. }
            | Sink::Noop
            | Sink::ElseAlways
            | Sink::StrParts { .. }
            | Sink::Cg { .. }
            | Sink::CgAct(_)
            | Sink::VarInfo(_)
            | Sink::EndIf => {}
            _ => targets.clear(),
        }
        targets.dedup();
        targets.retain(|&to| {
            if is_return || is_call {
                entry_ops.contains_key(&(*id, to))
            } else {
                depths.get(&(*id, to)).is_some_and(|&(depth, _)| depth < MAX_DEPTH)
            }
        });
        let depth = targets
            .iter()
            .map(|&to| depths.get(&(*id, to)).map_or(0, |entry| entry.0))
            .max()
            .unwrap_or(0)
            + 1;
        let opcode = body[0].opcode;
        depths.insert((*id, *pc), (depth, opcode));
        if targets.is_empty() {
            continue;
        }
        writeln!(
            code,
            "fn link_{id}_{pc}(vm:&mut Vm,st:&mut ExecState,c:&mut Chain)->Flow {{"
        )
        .unwrap();
        writeln!(code, "match c.step(vm,st,{id},{pc},{opcode},block_{id}_{pc}) {{Flow::Next if st.script_id=={id}=>{{}}, other=>return other}} match st.pc {{").unwrap();
        for &to in &targets {
            let (depth, op) = if is_return || is_call {
                (depths.get(&(*id, to)).map_or(0, |entry| entry.0), entry_ops[&(*id, to)])
            } else {
                depths[&(*id, to)]
            };
            if depth > 1 && !is_call {
                writeln!(code, "{to}=>link_{id}_{to}(vm,st,c),").unwrap();
            } else {
                writeln!(code, "{to}=>c.step(vm,st,{id},{to},{op},block_{id}_{to}),").unwrap();
            }
        }
        code.push_str("_=>Flow::Next}}\n");
        links.insert((*id, *pc), targets);
    }
    links
}
