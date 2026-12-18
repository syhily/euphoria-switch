use super::*;

impl Vm {
    #[cfg(not(target_os = "horizon"))]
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
            if !self.src.exists(&yu_vfs::LookupKey::new(
                path.as_bytes(),
                yu_vfs::Codec::Cp932,
            )?) {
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
            control_ends.extend(
                if_control_ends(&ops)
                    .into_iter()
                    .map(|(pc, end)| ((id, pc), end)),
            );
            let script = self.tables.script(id).expect("loaded script");
            for window in &script.windows {
                builder
                    .windows
                    .push(script.window_payload(window).unwrap_or_default());
            }
            let encoded = archive::encode(&ops, &builder);
            let restored = archive::decode(&encoded, ops.len()).expect("valid generated IR");
            assert_eq!(
                archive::encode(&restored.0, &restored.1),
                encoded,
                "script {id} failed IR round trip"
            );
            let fingerprint = archive::fingerprint(self.tables.script(id).expect("loaded script"));
            let start = data.len();
            data.extend_from_slice(&encoded);
            let digest = crate::sysvar_abi::sha256_hex(&encoded);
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
                if pc < covered_until
                    && ((hits < 10000 && !(cgact_op && hits >= 100)) || resume_sites.contains(&pc))
                {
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
                    let shifts = body
                        .iter()
                        .filter(|s| matches!(s.sink, Sink::Shift(..)))
                        .count();
                    let score = hits
                        .saturating_mul(shifts.max(1) as u64)
                        .saturating_mul(if cgact { 32 } else { 1 });
                    if is_fragmented_loop(&body) {
                        resume_sites.insert(pc);
                        resume_sites.extend(
                            loop_segments(&body)
                                .into_iter()
                                .map(|(start, _)| pc + start),
                        );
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
        let loops = selected
            .iter()
            .filter(|(_, _, _, body)| is_loop(body))
            .count();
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
        let links = emit_links(
            &mut code,
            &selected,
            &control_ends,
            &return_sites,
            &call_targets,
        );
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
                writeln!(
                    code,
                    "({pc}, {:?}, block_{id}_{pc}, {link}),",
                    format!("{body:?}")
                )
                .unwrap();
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

#[cfg(yu_aot)]
impl Vm {
    #[inline]
    pub(crate) fn run_native_chain(&mut self, st: &mut ExecState) -> usize {
        if let Some(mut profile) = self.native_profile.take() {
            let blocks = self.native_chain(st, Some(&mut profile));
            self.native_profile = Some(profile);
            blocks
        } else {
            self.native_chain(st, None)
        }
    }

    #[inline(always)]
    pub(super) fn native_chain(
        &mut self,
        st: &mut ExecState,
        mut profile: Option<&mut crate::vm::NativeProfile>,
    ) -> usize {
        debug_assert!(self.fused_commands.is_some());
        let before = self.command_hits.total;
        let mut chain = Chain {
            profile: profile.as_deref_mut(),
            ..Chain::default()
        };
        let mut indirect = 0u64;
        let exit = loop {
            let (script, pc) = (st.script_id, st.pc);
            let Some(Some(table)) = self.compiled.get(script as usize) else {
                break "missing_script";
            };
            let Some(op) = table.ops.get(pc as usize) else {
                break "outside_script";
            };
            let Plan::Native(index) = op.plan else {
                break match op.plan {
                    Plan::Generic => "handler",
                    _ => "planned",
                };
            };
            let opcode = op.opcode;
            indirect += 1;
            let flow = match table.native[index as usize].0 {
                Dispatch::Single(run) => chain.step(self, st, script, pc, opcode, run),
                Dispatch::Linked(run) => run(self, st, &mut chain),
            };
            match flow {
                Flow::Guard => break "guard",
                Flow::Effect => break "effect",
                Flow::Next | Flow::Resume => {}
            }
        };
        let blocks = chain.blocks;
        if indirect != 0 {
            let guards = u64::from(exit == "guard");
            self.aot_stats.native_indirect += indirect;
            self.aot_stats.native_direct += blocks as u64 + guards - indirect;
            self.aot_stats.native_guards += guards;
        }
        if blocks != 0 {
            if let Some(p) = profile {
                *p.lengths.entry(blocks).or_default() += 1;
                *p.exits.entry(((st.script_id, st.pc), exit)).or_default() += 1;
            }
            self.aot_stats.native += self.command_hits.total - before;
            self.aot_stats.native_blocks += blocks as u64;
            self.aot_stats.native_chains += 1;
        }
        blocks
    }

    pub(crate) fn bound_runtime(&self, id: u32, opcode: u8) -> Option<Runtime> {
        if self.fused_commands.is_none() || !self.compiled.get(id as usize)?.as_ref()?.from_archive
        {
            return None;
        }
        RUNTIME.get(opcode as usize).copied().flatten()
    }
}
