use super::*;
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
            if let Some(result) = self.other_on_script_loaded(script_id) {
                result?;
            }
            self.ensure_compiled(script_id);
            return Ok(());
        }
        self.tables.load_script(self.src.as_ref(), script_id)?;
        self.apply_script_locals(script_id);
        if let Some(result) = self.other_on_script_loaded(script_id) {
            result?;
        }
        self.ensure_compiled(script_id);
        Ok(())
    }

    pub(crate) fn ensure_compiled(&mut self, script_id: u32) {
        if self
            .compiled
            .get(script_id as usize)
            .is_some_and(Option::is_some)
        {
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
                ))
            }
        };
        cmd.windows.clear();
        let record_delimited = self.semantics.window_payload
            == crate::semantics::WindowPayloadMode::RecordDelimited
            || self.data_loose;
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
                        if let Some((records, new_len)) =
                            crate::expr::decode_self_delimited(window, tail, window_codec)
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
                let replacements: Vec<yu_format::literal::Replacement<'_>> = entries
                    .iter()
                    .map(|entry| yu_format::literal::Replacement {
                        segment: entry.segment,
                        bytes: &entry.bytes,
                    })
                    .collect();
                match yu_format::literal::rewrite_payload(window_codec, payload, &replacements) {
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
                (Some(crate::value::Value::Str(name)), true) if !name.is_empty() => {
                    self.find_label_target(name)
                }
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

        cmd.varact_plan =
            (name == "VARACT").then(|| handlers::build_varact_plan(&cmd.param_names, &cmd.windows));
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
            self.report(diag::verbose(
                code::rt::SCRIPT_ERROR,
                Boundary::Script,
                error,
            ));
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

    pub(crate) fn read_var(
        &self,
        st: &ExecState,
        var: VarRef,
        indices: &[i64],
    ) -> Result<Value, Diag> {
        if var.id < self.sys_count {
            return crate::sysvar::read(self, st, var, indices);
        }
        self.store.read(var, indices)
    }

    #[inline]
    pub(crate) fn canonical_var(&self, var: VarRef) -> VarRef {
        if !var.space.is_legacy() {
            return var;
        }

        let ty = if self
            .store
            .shape(VarRef::new(VarSpace::At, var.id))
            .is_some()
        {
            crate::value::ElemType::Int
        } else if self
            .store
            .shape(VarRef::new(VarSpace::Dollar, var.id))
            .is_some()
        {
            crate::value::ElemType::Str
        } else if var.id < self.sys_count {
            match self.sysvars().get(var.id).map(|d| d.value_type) {
                Some(3) => crate::value::ElemType::Str,
                Some(2) => crate::value::ElemType::Float,
                _ => crate::value::ElemType::Int,
            }
        } else {
            match var.space {
                VarSpace::LegacyStr => crate::value::ElemType::Str,
                _ => crate::value::ElemType::Int,
            }
        };
        VarRef::new(VarSpace::for_elem(ty), var.id)
    }

    #[inline]
    pub(crate) fn script_is_v2(&self, script_id: u32) -> bool {
        self.tables
            .script(script_id)
            .is_some_and(crate::tables::ScriptFile::is_v2)
    }

    pub(crate) fn var_shape_into(
        &self,
        var: VarRef,
        out: &mut smallvec::SmallVec<[usize; 8]>,
    ) -> Option<crate::value::ElemType> {
        if var.id < self.sys_count {
            let d = self.sysvars().get(var.id)?;
            let ty = match d.value_type {
                2 => crate::value::ElemType::Float,
                3 => crate::value::ElemType::Str,
                _ => crate::value::ElemType::Int,
            };
            out.clear();
            out.extend(d.dims.iter().map(|&x| x as usize));
            return Some(ty);
        }
        let target = if var.space.is_legacy() {
            self.canonical_var(var)
        } else {
            var
        };
        let (ty, dims) = self.store.shape(target)?;
        out.clear();
        out.extend_from_slice(dims);
        Some(ty)
    }

    pub(crate) fn var_type(&self, var: VarRef) -> Option<crate::value::ElemType> {
        if var.id < self.sys_count {
            let d = self.sysvars().get(var.id)?;
            return Some(match d.value_type {
                2 => crate::value::ElemType::Float,
                3 => crate::value::ElemType::Str,
                _ => crate::value::ElemType::Int,
            });
        }
        let target = if var.space.is_legacy() {
            self.canonical_var(var)
        } else {
            var
        };
        self.store.shape(target).map(|(ty, _)| ty)
    }

    pub(crate) fn var_shape(&self, var: VarRef) -> Option<(crate::value::ElemType, Vec<usize>)> {
        let mut out: smallvec::SmallVec<[usize; 8]> = smallvec::SmallVec::new();
        let ty = self.var_shape_into(var, &mut out)?;
        Some((ty, out.into_vec()))
    }

    pub(crate) fn decoded_window(
        &mut self,
        payload: &[u8],
    ) -> Result<Rc<[crate::expr::RawInstr]>, Diag> {
        let key = window_hash(payload);
        if let Some(bucket) = self.decode_cache.get(&key) {
            if let Some(hit) = bucket.iter().find(|entry| entry.payload == payload) {
                return Ok(Rc::clone(&hit.instrs));
            }
        }
        let decoded: Rc<[crate::expr::RawInstr]> = crate::expr::decode(payload)?.into();
        if self.decode_cache_entries >= DECODE_CACHE_CAP {
            self.decode_cache.clear();
            self.decode_cache_entries = 0;
        }
        self.decode_cache
            .entry(key)
            .or_default()
            .push(DecodedWindow {
                payload: payload.to_vec(),
                instrs: Rc::clone(&decoded),
            });
        self.decode_cache_entries += 1;
        Ok(decoded)
    }

    pub(crate) fn eval_window(&mut self, st: &ExecState, w: &CmdWindow) -> Result<Value, Diag> {
        if let Some(value) = &w.const_value {
            return Ok(value.clone());
        }
        if let Some(expr) = w.int_expr {
            if let Some(value) = self.eval_int_expr(expr) {
                return Ok(Value::Int(value));
            }
        }
        if let Some(simple) = w.simple {
            let codec = self.script_codec;
            let mut access = VmAccess { vm: self, st };
            return Evaluator::with_codec(&mut access, codec).eval_simple(&simple);
        }
        let decoded;
        let instrs = match &w.instrs {
            Some(instrs) => instrs.as_ref(),
            None => {
                decoded = self.decoded_window(&w.payload)?;
                decoded.as_ref()
            }
        };
        if let Some(var) = crate::expr::single_value_var(instrs) {
            let mut access = VmAccess { vm: self, st };
            return access.read(var, &[]);
        }
        let mut stack = std::mem::take(&mut self.eval_scratch);
        let mut access = VmAccess { vm: self, st };
        let r = Evaluator::with_codec(&mut access, self.script_codec)
            .eval_value_instrs(instrs, &mut stack);
        self.eval_scratch = stack;
        r
    }

    pub(crate) fn eval_window_int(&mut self, st: &ExecState, w: &CmdWindow) -> Result<i64, Diag> {
        if let Some(value) = &w.const_value {
            return value.to_int_param();
        }
        if let Some(expr) = w.int_expr {
            if let Some(value) = self.eval_int_expr(expr) {
                return Ok(value);
            }
        }
        if let Some(simple) = w.simple {
            let codec = self.script_codec;
            let mut access = VmAccess { vm: self, st };
            return Evaluator::with_codec(&mut access, codec)
                .with_int_flavor()
                .eval_simple(&simple)?
                .to_int_param();
        }
        let decoded;
        let instrs = match &w.instrs {
            Some(instrs) => instrs.as_ref(),
            None => {
                decoded = self.decoded_window(&w.payload)?;
                decoded.as_ref()
            }
        };
        if let Some(var) = crate::expr::single_value_var(instrs) {
            let mut access = VmAccess { vm: self, st };
            return access.read(var, &[])?.to_int_param();
        }
        let mut stack = std::mem::take(&mut self.eval_scratch);
        let mut access = VmAccess { vm: self, st };
        let r = Evaluator::with_codec(&mut access, self.script_codec)
            .with_int_flavor()
            .eval_value_instrs(instrs, &mut stack)
            .and_then(|v| v.to_int_param());
        self.eval_scratch = stack;
        r
    }

    pub(crate) fn eval_window_ref<'a>(
        &mut self,
        st: &ExecState,
        w: &'a CmdWindow,
    ) -> Result<std::borrow::Cow<'a, Value>, Diag> {
        if let Some(value) = &w.const_value {
            return Ok(std::borrow::Cow::Borrowed(value));
        }
        Ok(std::borrow::Cow::Owned(self.eval_window(st, w)?))
    }

    pub(crate) fn eval_lvalue_window(
        &mut self,
        st: &ExecState,
        w: &CmdWindow,
    ) -> Result<LValue, Diag> {
        if let Some(plan) = &w.lvalue_plan {
            let codec = self.script_codec;
            let mut access = VmAccess { vm: self, st };
            return Evaluator::with_codec(&mut access, codec).eval_lvalue_plan(plan);
        }
        let decoded;
        let instrs = match &w.instrs {
            Some(instrs) => instrs.as_ref(),
            None => {
                decoded = self.decoded_window(&w.payload)?;
                decoded.as_ref()
            }
        };
        if let Some(var) = crate::expr::single_var(instrs) {
            return Ok(crate::expr::LValue {
                var,
                indices: smallvec::SmallVec::new(),
            });
        }
        let mut stack = std::mem::take(&mut self.eval_scratch);
        let mut access = VmAccess { vm: self, st };
        let r = Evaluator::with_codec(&mut access, self.script_codec)
            .eval_lvalue_instrs_with(instrs, &mut stack);
        self.eval_scratch = stack;
        r
    }

    pub(crate) fn param_plan(&self, opcode: u8, slot: u8) -> (usize, crate::expr::ParamTy) {
        self.param_plans
            .get(usize::from(opcode))
            .and_then(|plan| plan.get(usize::from(slot)))
            .copied()
            .unwrap_or((1, crate::expr::ParamTy::Raw))
    }

    pub(crate) fn param_name(&self, opcode: u8, slot: u8) -> Option<String> {
        self.tables
            .boot
            .yscm
            .param(opcode, slot)
            .map(|p| p.name.clone())
    }

    pub fn script_name(&self, script_id: u32) -> String {
        self.tables.script_path(script_id)
    }
}
