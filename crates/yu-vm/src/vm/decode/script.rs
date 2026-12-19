use std::rc::Rc;

use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::diag;
use crate::vm::Cmd;
use crate::vm::CmdWindow;
use crate::vm::Vm;
use crate::vm::handlers;
impl Vm {
    pub(crate) fn current_cmd(&self) -> Option<&Cmd> {
        let table = self.compiled.get(self.cur_script as usize)?.as_ref()?;
        table.cmds.get(self.cur_pc as usize)?.as_deref()
    }

    pub(crate) fn locate(&self, d: Diag) -> Diag {
        if !matches!(d.where_, yu_diag::Loc::None) {
            return d;
        }
        let file = self.script_name(self.cur_script);
        let task = (!self.cur_task.is_empty()).then(|| self.cur_task.clone());
        let cmd = self.current_cmd().map(|cmd| cmd.name.clone());
        diag::at_script_task(d, file, task, self.cur_pc, cmd)
    }

    pub(crate) fn ensure_script(&mut self, script_id: u32) -> Result<(), Diag> {
        if self.tables.script(script_id).is_some() {
            if let Some(result) = self.extension_on_script_loaded(script_id) {
                result?;
            }
            self.ensure_compiled(script_id);
            return Ok(());
        }
        self.tables.load_script(self.src.as_ref(), script_id)?;
        self.apply_script_locals(script_id);
        if let Some(result) = self.extension_on_script_loaded(script_id) {
            result?;
        }
        self.ensure_compiled(script_id);
        Ok(())
    }

    pub(crate) fn ensure_compiled(&mut self, script_id: u32) {
        if self.compiled.get(script_id as usize).is_some_and(Option::is_some) {
            return;
        }
        let compiled = self.compile_script(script_id);
        let index = script_id as usize;
        if self.compiled.len() <= index {
            self.compiled.resize_with(index + 1, || None);
        }
        self.compiled[index] = Some(compiled);
    }

    pub(crate) fn fill_cmd(&mut self, script_id: u32, pc: u32, cmd: &mut Cmd) -> Result<(), Diag> {
        let literal_entries = self
            .translation
            .as_ref()
            .map(|table| table.literals_for(script_id, pc))
            .unwrap_or_default();
        let mut literal_applied = 0usize;
        let mut literal_missing = 0usize;
        let mut literal_errors: Vec<String> = Vec::new();
        let script = self.tables.script(script_id).expect("just loaded");
        let Some(group) = script.group(pc as usize) else {
            return Err(diag::fatal(
                code::rt::SCRIPT_ERROR,
                Boundary::Script,
                format!(
                    "s{} pc={} out of range (script has {} groups)",
                    script_id,
                    pc,
                    script.group_count()
                ),
            ));
        };

        cmd.param_names = self
            .param_names
            .get(usize::from(group.opcode))
            .cloned()
            .unwrap_or_default();
        let plans = self
            .compiled
            .get(script_id as usize)
            .and_then(Option::as_ref)
            .filter(|table| table.from_archive)
            .and_then(|table| Some((&table.windows, script.window_start(pc as usize)?)));
        let name = match self.tables.boot.yscm.command(group.opcode) {
            Some(decl) => decl.name.as_str(),
            None => {
                return Err(diag::fatal(
                    code::rt::CMD_UNKNOWN,
                    Boundary::Script,
                    format!(
                        "s{} pc={}: opcode {} is not in the project's ysc.ybn ({} commands)",
                        script_id,
                        pc,
                        group.opcode,
                        self.tables.boot.yscm.len()
                    ),
                ));
            }
        };
        cmd.windows.clear();
        let record_delimited =
            self.semantics.window_payload == crate::semantics::WindowPayloadMode::RecordDelimited || self.data_loose;
        let window_codec = self.script_codec;

        let mut stale_windows: Vec<(u8, u32, u32)> = Vec::new();
        for (window_index, rec) in script.group_windows(pc as usize).iter().enumerate() {
            let strict = script.window_payload(rec).ok_or_else(|| {
                diag::fatal(
                    code::fmt::OUT_OF_BOUNDS,
                    Boundary::Format,
                    format!(
                        "s{} pc={}: window payload {}+{} exceeds the shared pool",
                        script_id, pc, rec.offset, rec.length
                    ),
                )
            })?;
            let mut instrs = match plans {
                Some((windows, start)) => windows.materialize(start + window_index, strict),
                None => crate::expr::decode(strict)
                    .ok()
                    .map(Rc::<[crate::expr::RawInstr]>::from),
            };
            let mut extended: Option<Vec<u8>> = None;
            if record_delimited {
                let retry = strict.first() == Some(&0x4d)
                    && match &instrs {
                        Some(_) => crate::expr::window_literal_unclosed(strict, window_codec),
                        None => true,
                    };
                if retry {
                    if let Some((window, tail)) = script.window_payload_with_tail(rec) {
                        if let Some((records, new_len)) = crate::expr::decode_self_delimited(window, tail, window_codec)
                        {
                            if new_len > window.len() {
                                let start = rec.offset as usize;
                                if let Some(bytes) = script.pool().get(start..start + new_len) {
                                    extended = Some(bytes.to_vec());
                                    stale_windows.push((rec.kind, rec.length, new_len as u32));
                                }
                            }
                            instrs = Some(Rc::<[crate::expr::RawInstr]>::from(records));
                        }
                    }
                }
            }
            let mut payload: &[u8] = extended.as_deref().unwrap_or(strict);

            let mut rewritten_payload: Option<Vec<u8>> = None;
            if let Some(entries) = literal_entries
                .iter()
                .find(|(window, _)| usize::from(*window) == window_index)
                .map(|(_, entries)| entries)
            {
                let replacements: Vec<yu_format::script::literal::Replacement<'_>> = entries
                    .iter()
                    .map(|entry| yu_format::script::literal::Replacement {
                        segment: entry.segment,
                        bytes: &entry.bytes,
                    })
                    .collect();
                match yu_format::script::literal::rewrite_payload(window_codec, payload, &replacements) {
                    Ok(result) => {
                        literal_applied += result.applied;
                        literal_missing += result.missing;
                        if let Some(bytes) = result.payload {
                            instrs = crate::expr::decode(&bytes)
                                .ok()
                                .map(Rc::<[crate::expr::RawInstr]>::from);
                            rewritten_payload = Some(bytes);
                        }
                    }
                    Err(error) => literal_errors.push(format!(
                        "s{} pc{} window {window_index} translated-constant rewrite failed: {error} (keeping the original text)",
                        script_id, pc
                    )),
                }
            }
            if let Some(bytes) = rewritten_payload.as_deref() {
                payload = bytes;
            }
            let const_value = instrs.as_deref().and_then(crate::expr::const_value_instrs);
            let lvalue_plan = instrs.as_deref().and_then(crate::expr::lvalue_plan);
            let simple = instrs.as_deref().and_then(crate::expr::simple_expr);

            let eval_fails = match &instrs {
                None => !payload.is_empty(),
                Some(instrs) => !instrs.iter().all(crate::expr::instr_supported),
            };
            let label_const = instrs
                .as_deref()
                .is_some_and(|list| list.iter().all(|i| !matches!(i.op, 0x48 | 0x56 | 0x76)));
            let label = match (&const_value, label_const) {
                (Some(crate::value::Value::Str(name)), true) if !name.is_empty() => self.find_label_target(name),
                _ => None,
            };
            cmd.windows.push(CmdWindow {
                rec: *rec,
                payload: payload.to_vec(),
                instrs,
                const_value,
                lvalue_plan,
                simple,
                eval_fails,
                label_const,
                label,
                int_expr: self.window_int_expr(simple),
            });
        }
        cmd.opcode = group.opcode;
        cmd.name.clear();
        cmd.name.push_str(name);
        cmd.pc = pc;

        cmd.varact_plan = (name == "VARACT").then(|| handlers::build_varact_plan(&cmd.param_names, &cmd.windows));
        cmd.call_translated = self
            .translation
            .as_ref()
            .is_some_and(|table| table.has_call(script_id, pc));
        if literal_applied > 0 || literal_missing > 0 {
            if let Some(table) = self.translation.as_mut() {
                table.note_literal_rewrite(literal_applied, literal_missing);
            }
        }
        for error in literal_errors {
            self.report(diag::verbose(code::rt::SCRIPT_ERROR, Boundary::Script, error));
        }
        for (kind, declared, actual) in stale_windows {
            let key = (script_id, pc, u16::from(kind));
            if self.window_payload_reported.insert(key) {
                self.report(diag::verbose(
                    code::rt::WINDOW_LENGTH_STALE,
                    Boundary::Format,
                    format!(
                        "s{} pc={}: window argument {kind} has length={declared} smaller than the record's self-delimiting \
                         {actual} bytes; padded by delimiter (localization/repack legacy metadata,\
                         see DIV-RT-068)",
                        script_id, pc
                    ),
                ));
            }
        }
        Ok(())
    }

    #[inline]
    pub(crate) fn script_is_v2(&self, script_id: u32) -> bool {
        self.tables
            .script(script_id)
            .is_some_and(crate::tables::ScriptFile::is_v2)
    }

    pub fn script_name(&self, script_id: u32) -> String {
        self.tables.script_path(script_id)
    }
}
