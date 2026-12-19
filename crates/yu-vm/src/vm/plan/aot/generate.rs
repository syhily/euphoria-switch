use std::fmt::Write;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_model::code;
use yu_model::diag;

use crate::vm::HandlerKind;
use crate::vm::Vm;
use crate::vm::plan::Plan;
use crate::vm::plan::aot::Sink;
use crate::vm::plan::aot::control_flow::is_loop;
use crate::vm::plan::aot::emit;
use crate::vm::plan::aot::emit_links;
use crate::vm::plan::aot::if_control_ends;
use crate::vm::plan::aot::is_fragmented_loop;
use crate::vm::plan::aot::local_return_sites;
use crate::vm::plan::aot::loop_segments;
use crate::vm::plan::aot::native_block;
use crate::vm::plan::archive;

impl Vm {
    pub fn generate_aot(
        mut self,
        counts: &std::collections::BTreeMap<(u32, usize), u64>,
    ) -> Result<(String, Vec<u8>), Diag> {
        let ids: Vec<_> = self.tables.script_paths.keys().copied().collect();
        let mut data = Vec::new();
        let mut index = String::new();
        let abi = archive::abi(&self);
        let mut selected = Vec::new();
        let mut control_ends = std::collections::BTreeMap::new();
        let mut return_sites = std::collections::BTreeMap::new();
        let mut call_targets = std::collections::BTreeMap::new();
        let mut total = 0;
        let mut eligible = 0;
        let mut missing = 0;
        for &id in &ids {
            let path = format!("ysbin/yst{id:05}.ybn");
            if !self
                .src
                .exists(&yu_vfs::LookupKey::new(path.as_bytes(), yu_format::Codec::Cp932)?)
            {
                missing += 1;
                continue;
            }
            self.tables.load_script(self.src.as_ref(), id)?;
            let (ops, mut builder) = self.lower_script(id);
            let sites = local_return_sites(id, &ops, &builder);
            for (pc, op) in ops.iter().enumerate() {
                let Plan::Gosub(index) = op.plan else {
                    continue;
                };
                if let Some(call) = builder.calls.get(index as usize) {
                    call_targets.insert((id, pc), call.target);
                }
            }
            if !sites.is_empty() {
                return_sites.insert(id, sites);
            }
            control_ends.extend(if_control_ends(&ops).into_iter().map(|(pc, end)| ((id, pc), end)));
            let script = self.tables.script(id).expect("loaded script");
            for window in &script.windows {
                builder.windows.push(script.window_payload(window).unwrap_or_default());
            }
            let encoded = archive::encode(&ops, &builder).map_err(|_| {
                diag::fatal(
                    code::rt::SCRIPT_ERROR,
                    Boundary::Script,
                    format!("script {id} lowered to non-archivable IR"),
                )
            })?;
            let restored = archive::decode(&encoded, ops.len()).ok_or_else(|| {
                diag::fatal(
                    code::rt::SCRIPT_ERROR,
                    Boundary::Script,
                    format!("script {id} failed IR round-trip decode"),
                )
            })?;
            assert_eq!(
                archive::encode(&restored.0, &restored.1).ok(),
                Some(encoded.clone()),
                "script {id} failed IR round trip"
            );
            let fingerprint = archive::fingerprint(self.tables.script(id).expect("loaded script"));
            let start = data.len();
            data.extend_from_slice(&encoded);
            let digest = yu_model::sysvar_abi::sha256_hex(&encoded);
            writeln!(
                index,
                "{id} => Some(({start}..{}, {fingerprint:?}, {digest:?})),",
                data.len()
            )
            .unwrap();
            total += ops.len();
            let mut covered_until = 0;
            let mut resume_sites = std::collections::BTreeSet::new();
            for pc in 0..ops.len() {
                let mut hits = counts.get(&(id, pc)).copied().unwrap_or(0);
                if let Plan::Loop { end_pc, .. } = ops[pc].plan {
                    hits = hits.max(counts.get(&(id, end_pc as usize)).copied().unwrap_or(0));
                }
                let cgact_op = matches!(ops[pc].plan, Plan::CgAct(_));
                if pc < covered_until && ((hits < 10000 && !(cgact_op && hits >= 100)) || resume_sites.contains(&pc)) {
                    continue;
                }
                let body = native_block(&ops, &builder, &[], pc);
                if body.is_empty() {
                    continue;
                }
                let end = pc + body.len();
                eligible += end.saturating_sub(covered_until.max(pc));
                covered_until = covered_until.max(end);
                let cgact = cgact_op;
                if hits >= 2000 || (cgact && hits >= 100) {
                    let shifts = body.iter().filter(|s| matches!(s.sink, Sink::Shift(..))).count();
                    let score = hits
                        .saturating_mul(shifts.max(1) as u64)
                        .saturating_mul(if cgact { 32 } else { 1 });
                    if is_fragmented_loop(&body) {
                        resume_sites.insert(pc);
                        resume_sites.extend(loop_segments(&body).into_iter().map(|(start, _)| pc + start));
                    }
                    selected.push((score, id, pc, body));
                }
            }
            self.tables.scripts[id as usize] = None;
        }
        selected.sort_by_key(|(score, id, pc, _)| (std::cmp::Reverse(*score), *id, *pc));
        let candidates = selected.len();
        let mut primary = Vec::new();
        let mut cgact = Vec::new();
        for row in selected {
            if matches!(row.3.first().map(|s| &s.sink), Some(Sink::CgAct(_))) {
                cgact.push(row);
            } else {
                primary.push(row);
            }
        }
        primary.truncate(1280);
        cgact.truncate(32);
        selected = primary;
        selected.extend(cgact);
        if selected.is_empty() {
            return Err(diag::fatal(
                code::rt::SCRIPT_ERROR,
                Boundary::Script,
                "no eligible AOT blocks",
            ));
        }
        selected.sort_by_key(|(_, id, pc, _)| (*id, *pc));
        eprintln!(
            "yu-aot: scripts={} missing={missing} commands={total} native_ir={eligible} candidates={candidates} native_blocks={}",
            ids.len(),
            selected.len()
        );
        let loops = selected.iter().filter(|(_, _, _, body)| is_loop(body)).count();
        eprintln!("yu-aot: native_loops={loops}");
        let mut code = String::new();
        code.push_str("static RUNTIME: &[Option<Runtime>] = &[\n");
        for kind in &self.handler_of {
            let kind = match kind {
                HandlerKind::Unknown => {
                    code.push_str("None,\n");
                    continue;
                }
                HandlerKind::Domain(domain) => format!("Domain(Domain::{domain:?})"),
                other => format!("{other:?}"),
            };
            writeln!(
                code,
                "Some(|vm,st,task,cmd| vm.invoke_handler(HandlerKind::{kind},st,task,cmd,None)),"
            )
            .unwrap();
        }
        code.push_str("];\n");
        for (_, id, pc, body) in &selected {
            emit(&mut code, *id, *pc, body);
        }
        let links = emit_links(&mut code, &selected, &control_ends, &return_sites, &call_targets);
        eprintln!("yu-aot: linked_entries={}", links.len());
        code.push_str("fn entries(id:u32)-> &'static [Entry<'static>] {match id {\n");
        for id in selected
            .iter()
            .map(|row| row.1)
            .collect::<std::collections::BTreeSet<_>>()
        {
            writeln!(code, "{id}=>&[").unwrap();
            for (_, _, pc, body) in selected.iter().filter(|(_, sid, _, _)| *sid == id) {
                let link = match links.get(&(id, *pc)) {
                    Some(targets) => format!("Some((link_{id}_{pc}, &{targets:?}))"),
                    None => "None".to_owned(),
                };
                writeln!(code, "({pc}, {:?}, block_{id}_{pc}, {link}),", format!("{body:?}")).unwrap();
            }
            code.push_str("],\n");
        }
        code.push_str("_=>&[]}}\n");
        writeln!(code, "const ABI: &str = {abi:?};").unwrap();
        writeln!(code, "fn archive_slot(id:u32) -> Option<(std::ops::Range<usize>, &'static str, &'static str)> {{ match id {{ {index} _ => None }} }}").unwrap();
        eprintln!(
            "yu-aot: archived_scripts={} IR_bytes={}",
            ids.len() - missing,
            data.len()
        );
        Ok((code, data))
    }
}
