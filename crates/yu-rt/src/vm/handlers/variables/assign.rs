use super::*;
impl Vm {
    pub(crate) fn op_let(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        if (cmd.windows[0].rec.slot >> 8) == 0 {
            if let Some(plan) = &cmd.windows[0].lvalue_plan {
                let space = plan.var.space;
                if matches!(
                    space,
                    crate::value::VarSpace::At | crate::value::VarSpace::Dollar
                ) && plan.var.id >= self.sys_count
                {
                    if let Some(value) = &cmd.windows[1].const_value {
                        if let Some(indices) = self.lvalue_indices_fast(plan) {
                            self.store.write_owned(plan.var, &indices, value.clone())?;
                            return Ok(StepOutcome::Continue);
                        }
                    }
                }
            }
        }
        if cmd.windows.len() != 2 {
            return Err(diag::fatal(
                code::rt::CMD_WINDOWS,
                Boundary::Script,
                format!("LET window count {} != 2", cmd.windows.len()),
            )
            .into());
        }
        let mut lval = self.eval_lvalue_window(st, &cmd.windows[0])?;

        lval.var = self.canonical_var(lval.var);
        if matches!(lval.var.space, VarSpace::Other(_)) {
            return Err(diag::unimplemented(
                code::rt::EXPR_UNSUPPORTED,
                Boundary::Script,
                format!(
                    "write to the unevidenced variable space {:#04x} ({}); this write is ignored (DIV-RT-017)",
                    lval.var.space.prefix(),
                    lval.var.display()
                ),
            )
            .into());
        }

        if lval.var.id < self.sys_count {
            if let Some(code) = self.binding().key_code_of_id(lval.var.id) {
                let rhs = self.eval_window(st, &cmd.windows[1])?;
                let v = rhs.as_int().unwrap_or(0);
                self.input_state_mut().set_counter_code(i64::from(code), v);
                return Ok(StepOutcome::Continue);
            }

            let button_family = {
                let name = self
                    .sysvars()
                    .get(lval.var.id)
                    .map(|d| d.name.as_str())
                    .unwrap_or("");
                button_family_rest(name).is_some()
            };
            if button_family {
                let button_name = self
                    .sysvars()
                    .get(lval.var.id)
                    .map(|d| d.name.trim_start_matches('_').to_string())
                    .unwrap_or_default();
                let rhs = self.eval_window(st, &cmd.windows[1])?;
                let v = rhs.to_int_lossy();
                self.input_state_mut().set_counter(&button_name, v);
                return Ok(StepOutcome::Continue);
            }

            let name: String = self
                .sysvars()
                .get(lval.var.id)
                .map(|d| d.name.clone())
                .unwrap_or_default();

            if name == "_INP" {
                let rhs = self.eval_window(st, &cmd.windows[1])?;
                let v = rhs.as_int().unwrap_or(0);

                let code = lval.indices.first().copied().unwrap_or(0);

                self.input_state_mut().set_counter_code(code, v);
                return Ok(StepOutcome::Continue);
            }

            if name == "_KEYLAST" || name == "_MOUSELAST" {
                let rhs = self.eval_window(st, &cmd.windows[1])?;
                let v = rhs.as_int().unwrap_or(0);

                self.input_state_mut().set_last(name == "_KEYLAST", v);
                return Ok(StepOutcome::Continue);
            }

            if name == "_MENUCODE" {
                let rhs = self.eval_window(st, &cmd.windows[1])?;
                let v = rhs.as_int().unwrap_or(0);
                self.set_menu_code(v);
                return Ok(StepOutcome::Continue);
            }
            if name == "_WINDOW_EXEC_MAX"
                || name == "_WINDOW_EXEC_MIN"
                || name == "_WINDOW_EXEC_CLOSE"
                || name == "_WINDOW_EXEC_CAPTION"
            {
                let rhs = self.eval_window(st, &cmd.windows[1])?;
                let v = rhs.as_int().unwrap_or(0);
                let which = name.rsplit('_').next().unwrap_or("").to_string();
                self.set_window_exec(&which, v);
                return Ok(StepOutcome::Continue);
            }

            if name == "_TEXT" {
                let rhs = self.eval_window(st, &cmd.windows[1])?;
                let bytes = into_str_bytes(rhs)?;
                self.set_text(bytes);
                return Ok(StepOutcome::Continue);
            }

            if name == "_TEXT_FLAG" {
                let rhs = self.eval_window(st, &cmd.windows[1])?;
                let bytes = into_str_bytes(rhs)?;
                self.set_text_flags(bytes);
                return Ok(StepOutcome::Continue);
            }

            if name.starts_with("_CODE_") {
                let rhs = self.eval_window(st, &cmd.windows[1])?;
                let v = rhs.as_int().unwrap_or(0);
                let id = lval.var.id;
                self.input_state_mut().set_code(id, v);
                return Ok(StepOutcome::Continue);
            }

            if writable_pad_name(&name) {
                let is_num = name.starts_with("_PADNUM_");
                let base = name
                    .strip_prefix("_PADNUM_")
                    .or_else(|| name.strip_prefix("_PAD_"))
                    .unwrap_or("");
                let idx: Vec<i64> = lval.indices.iter().copied().collect();
                let code = match (base, idx.as_slice()) {
                    ("UP", [n]) | ("DOWN", [n]) | ("LEFT", [n]) | ("RIGHT", [n]) => {
                        let dir = match base {
                            "UP" => 0,
                            "DOWN" => 1,
                            "LEFT" => 2,
                            _ => 3,
                        };
                        crate::input::pad_dir_code(dir, *n)
                    }
                    ("BUTTON", [n, m]) => crate::input::pad_button_code(*n, *m),
                    _ => {
                        return Err(diag::fatal(
                            code::rt::SYSVAR_WRITE,
                            Boundary::Script,
                            format!("{name}: write index shape mismatch"),
                        )
                        .into())
                    }
                };
                let rhs = self.eval_window(st, &cmd.windows[1])?;
                let v = rhs.as_int().unwrap_or(0);
                self.input_state_mut().set_pad_counter(code, v, is_num);
                return Ok(StepOutcome::Continue);
            }

            if self.other.is_some() {
                if name == "_DROPFILE_NUM" {
                    let rhs = self.eval_window(st, &cmd.windows[1])?;

                    self.note_lossy_int_rhs("_DROPFILE_NUM", &rhs);
                    let v = rhs.to_int_lossy();
                    if let Some(state) = self.other.as_mut() {
                        state.drop_file_num = v as i32;
                    }
                    return Ok(StepOutcome::Continue);
                }

                if name == "_INT" {
                    let (slot, index) = match lval.indices.as_slice() {
                        [slot] => (*slot, 0i64),
                        [slot, index] => (*slot, *index),
                        _ => {
                            self.report(diag::recoverable(
                                code::rt::SYSVAR_WRITE,
                                Boundary::Script,
                                format!(
                                    "_INT writes need 1..2 indices (slot[, element]); got {}",
                                    lval.indices.len()
                                ),
                            ));
                            return Ok(StepOutcome::Continue);
                        }
                    };

                    if !(0..=i64::from(u16::MAX)).contains(&slot) {
                        self.report(diag::recoverable(
                            code::rt::SYSVAR_WRITE,
                            Boundary::Script,
                            format!(
                                "_INT target slot {slot} exceeds the variable id width 0..={}",
                                u16::MAX
                            ),
                        ));
                        return Ok(StepOutcome::Continue);
                    }
                    let Some(var) = self.store().find_by_id(slot as u16, VarSpace::At) else {
                        self.report(diag::recoverable(
                            code::rt::VAR_UNDECLARED,
                            Boundary::Script,
                            format!(
                                "_INT target variable @{slot} is not declared (official 0x1a6c6)"
                            ),
                        ));
                        return Ok(StepOutcome::Continue);
                    };
                    let Some(shape) = self.store().slot(var) else {
                        self.report(diag::recoverable(
                            code::rt::VAR_UNDECLARED,
                            Boundary::Script,
                            format!(
                                "_INT target variable @{slot} is not declared (official 0x1a6c6)"
                            ),
                        ));
                        return Ok(StepOutcome::Continue);
                    };
                    if shape.ty != ElemType::Int {
                        self.report(diag::recoverable(
                            code::rt::VAR_TYPE,
                            Boundary::Script,
                            format!("_INT target @{slot} is not an int (official 0x1a6c6)"),
                        ));
                        return Ok(StepOutcome::Continue);
                    }
                    let scalar = shape.dims.is_empty();

                    let write_index: &[i64] = if scalar {
                        if index != 0 {
                            self.report(diag::recoverable(
                                code::rt::VAR_SHAPE,
                                Boundary::Script,
                                format!("_INT target @{slot} is a scalar; element index {index} out of bounds"),
                            ));
                            return Ok(StepOutcome::Continue);
                        }
                        &[]
                    } else {
                        core::slice::from_ref(&index)
                    };
                    let rhs = self.eval_window(st, &cmd.windows[1])?;
                    self.note_lossy_int_rhs("_INT", &rhs);
                    let rhs = Value::Int(rhs.to_int_lossy());
                    let op = (cmd.windows[0].rec.slot >> 8) as u8;
                    let cur = self.store().read(var, write_index).unwrap_or(Value::Int(0));
                    let value = if op == 0 {
                        rhs
                    } else {
                        compound(op, &cur, &rhs)?
                    };
                    self.store.write(var, write_index, &value)?;
                    return Ok(StepOutcome::Continue);
                }

                if name == "_PINT" {
                    let Some(&n) = lval.indices.first() else {
                        self.report(diag::recoverable(
                            code::rt::SYSVAR_WRITE,
                            Boundary::Script,
                            "_PINT write missing the parameter number (official missing-argument behavior not evidenced; no guessing)",
                        ));
                        return Ok(StepOutcome::Continue);
                    };
                    if !(1..=16).contains(&n) {
                        self.report(diag::recoverable(
                            code::rt::SYSVAR_WRITE,
                            Boundary::Script,
                            format!("_PINT parameter number {n} outside 1..16"),
                        ));
                        return Ok(StepOutcome::Continue);
                    }
                    if lval.indices.len() > 1 {
                        self.report(diag::recoverable(
                            code::rt::SYSVAR_WRITE,
                            Boundary::Script,
                            format!(
                                "_PINT writes accept exactly one parameter number; got {} indices",
                                lval.indices.len()
                            ),
                        ));
                        return Ok(StepOutcome::Continue);
                    }
                    let idx = (n - 1) as usize;
                    let task = self.current_task().to_string();
                    let frame = self
                        .other
                        .as_ref()
                        .and_then(|s| s.gosub_frames.get(&task))
                        .and_then(|f| f.last());
                    let Some(frame) = frame else {
                        self.report(diag::recoverable(
                            code::rt::SYSVAR_WRITE,
                            Boundary::Script,
                            "_PINT write outside a GOSUB frame (official 0x18b1e)",
                        ));
                        return Ok(StepOutcome::Continue);
                    };
                    let cur = frame.args_int[idx].clone().unwrap_or(Value::Int(0));
                    let rhs = self.eval_window(st, &cmd.windows[1])?;
                    self.note_lossy_int_rhs("_PINT", &rhs);
                    let rhs = Value::Int(rhs.to_int_lossy());
                    let op = (cmd.windows[0].rec.slot >> 8) as u8;
                    let value = if op == 0 {
                        rhs
                    } else {
                        compound(op, &cur, &rhs)?
                    };
                    if let Some(state) = self.other.as_mut() {
                        if let Some(frame) =
                            state.gosub_frames.get_mut(&task).and_then(|f| f.last_mut())
                        {
                            frame.args_int[idx] = Some(value);
                        }
                    }
                    return Ok(StepOutcome::Continue);
                }
            }
        }

        if lval.var.id < self.sys_count {
            let name = self
                .sysvars()
                .get(lval.var.id)
                .map(|d| d.name.clone())
                .unwrap_or_else(|| lval.var.display());
            return Err(diag::unimplemented(
                code::rt::SYSVAR_WRITE,
                Boundary::Script,
                format!(
                    "write to system variable {name} (manually assignable, but the write semantics are not evidenced); this write is ignored (DIV-RT-007)"
                ),
            )
            .into());
        }
        let rhs = self.eval_window(st, &cmd.windows[1])?;
        let code = (cmd.windows[0].rec.slot >> 8) as u8;
        if code == 0 {
            self.store.write_owned(lval.var, &lval.indices, rhs)?;
        } else {
            let cur = self.read_lvalue(&lval)?;
            let value = compound(code, &cur, &rhs)?;
            self.store.write(lval.var, &lval.indices, &value)?;
        }
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn lvalue_indices_fast(
        &self,
        plan: &crate::expr::LValuePlan,
    ) -> Option<smallvec::SmallVec<[i64; 4]>> {
        let mut indices: smallvec::SmallVec<[i64; 4]> = smallvec::SmallVec::new();
        for expr in &plan.indices {
            let value = match *expr {
                crate::expr::IndexExpr::Const(v) => v,
                crate::expr::IndexExpr::Var(var) => {
                    if var.space != crate::value::VarSpace::At || var.id < self.sys_count {
                        return None;
                    }
                    self.store.scalar_int(var)?
                }
                crate::expr::IndexExpr::VarOpConst { var, op, value } => {
                    if var.space != crate::value::VarSpace::At || var.id < self.sys_count {
                        return None;
                    }
                    let lhs = self.store.scalar_int(var)?;
                    match op {
                        0x2b => lhs.wrapping_add(value),
                        0x2d => lhs.wrapping_sub(value),
                        0x2a => lhs.wrapping_mul(value),
                        0x41 => lhs & value,
                        0x4f => lhs | value,
                        0x5e => lhs ^ value,
                        _ => return None,
                    }
                }
            };
            indices.push(value);
        }
        Some(indices)
    }

    pub(crate) fn op_declare(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        if cmd.windows.is_empty() {
            return Err(
                windows_error(cmd, "the declare command is missing its variable window").into(),
            );
        }
        let ty = match cmd.name.as_str() {
            "INT" | "S_INT" => ElemType::Int,
            "FLT" | "S_FLT" => ElemType::Float,
            "STR" | "S_STR" => ElemType::Str,
            _ => unreachable!(),
        };

        if let Some(plan) = &cmd.windows[0].lvalue_plan {
            let init = match cmd.windows.get(1) {
                None => Some(ty.default_value()),
                Some(w) if w.payload.is_empty() => Some(ty.default_value()),
                Some(w) => w.const_value.clone(),
            };
            if plan.indices.is_empty() {
                if let Some(init) = init {
                    self.store.reset_declared(plan.var, ty, &[], &init);
                    return Ok(StepOutcome::Continue);
                }
            }
        }
        let target = self.decl_target(st, &cmd.windows[0])?;
        let dims: smallvec::SmallVec<[usize; 8]> =
            target.iter().map(|&d| d.max(0) as usize).collect();
        let init = match cmd.windows.get(1) {
            Some(w) if !w.payload.is_empty() => {
                let string_array_ref = ty == ElemType::Int
                    && self.semantics().ref_int_param == crate::semantics::RefIntParamMode::SlotId
                    && w.lvalue_plan.is_some();
                if string_array_ref {
                    let lv = self.eval_lvalue_window(st, w)?;
                    let slot_ty = self.store.slot(lv.var).map(|s| s.ty);
                    let is_str_array = slot_ty.is_some_and(|t| matches!(t, ElemType::Str));
                    if !lv.indices.is_empty() && is_str_array {
                        self.report(diag::verbose(
                            code::rt::PARAM_SLOT_TRACE,
                            Boundary::Script,
                            format!(
                                "INT declare reference -> slot: {} index{:?} -> id {}",
                                lv.var.display(),
                                lv.indices,
                                lv.var.id
                            ),
                        ));
                        Value::Int(i64::from(lv.var.id))
                    } else {
                        self.eval_window(st, w)?
                    }
                } else {
                    self.eval_window(st, w)?
                }
            }
            _ => ty.default_value(),
        };

        let decl_target = target_var(&cmd.windows[0])?;
        self.store.reset_declared(decl_target, ty, &dims, &init);
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn decl_target(
        &mut self,
        st: &ExecState,
        w: &CmdWindow,
    ) -> Result<smallvec::SmallVec<[i64; 4]>, VmError> {
        let lv = self.eval_lvalue_window(st, w)?;
        Ok(lv.indices)
    }

    pub(crate) fn write_target(
        &mut self,
        _st: &ExecState,
        target: &crate::expr::LValue,
        v: &Value,
    ) -> Result<(), VmError> {
        let var = self.canonical_var(target.var);
        if var.id < self.sys_count {
            return Err(diag::unimplemented(
                code::rt::SYSVAR_WRITE,
                Boundary::Script,
                format!(
                    "write to system variable {} (semantics not evidenced; DIV-RT-007)",
                    var.display()
                ),
            )
            .into());
        }
        self.store.write(var, &target.indices, v)?;
        Ok(())
    }

    pub(crate) fn write_target_owned(
        &mut self,
        _st: &ExecState,
        target: &crate::expr::LValue,
        v: Value,
    ) -> Result<(), VmError> {
        let var = self.canonical_var(target.var);
        if var.id < self.sys_count {
            return Err(diag::unimplemented(
                code::rt::SYSVAR_WRITE,
                Boundary::Script,
                format!(
                    "write to system variable {} (semantics not evidenced; DIV-RT-007)",
                    var.display()
                ),
            )
            .into());
        }
        self.store.write_owned(var, &target.indices, v)?;
        Ok(())
    }

    pub(crate) fn note_lossy_int_rhs(&mut self, name: &str, rhs: &Value) {
        if matches!(rhs, Value::Str(_)) {
            self.report(diag::recoverable(
                code::rt::SYSVAR_WRITE,
                Boundary::Script,
                format!(
                    "{name}: the string RHS is parsed as decimal and written to the int (official v555 string->int \
                     branch not evidenced; DIV-RT-077)"
                ),
            ));
        }
    }

    pub(crate) fn read_string_var<'a>(
        &'a mut self,
        st: &ExecState,
        var: VarRef,
        indices: &[i64],
        query: &str,
    ) -> Result<std::borrow::Cow<'a, [u8]>, VmError> {
        let canon = self.canonical_var(var);
        if canon.id >= self.sys_count {
            if let Some(bytes) = self.store.read_str(canon, indices)? {
                return Ok(std::borrow::Cow::Borrowed(bytes));
            }
        }
        let idx: smallvec::SmallVec<[i64; 4]> = if indices.is_empty() {
            let rank = self.var_shape(var).map_or(0, |(_, dims)| dims.len());
            smallvec::smallvec![0; rank]
        } else {
            indices.iter().copied().collect()
        };
        match self.read_var(st, var, &idx)? {
            Value::Str(bytes) => Ok(std::borrow::Cow::Owned(bytes)),
            other => Err(diag::fatal(
                code::rt::VAR_TYPE,
                Boundary::Script,
                format!(
                    "VARINFO {query} needs a string variable; got {}",
                    other.type_name()
                ),
            )
            .into()),
        }
    }

    pub(crate) fn read_lvalue(&self, lval: &crate::expr::LValue) -> Result<Value, yu_diag::Diag> {
        self.store.read(lval.var, &lval.indices)
    }

    pub(crate) fn restore_globals(
        &mut self,
        st: &ExecState,
        masks: &[u8; 3],
    ) -> Result<(), VmError> {
        let _ = st;

        let key =
            usize::from(masks[0]) | (usize::from(masks[1]) << 4) | (usize::from(masks[2]) << 8);
        let generation = self.store.generation();
        if self
            .last_global_restore
            .get(key)
            .copied()
            .flatten()
            .is_some_and(|last| last == generation)
        {
            self.restore_skips = self.restore_skips.saturating_add(1);
            return Ok(());
        }
        let mut rows = 0u64;

        for g in &self.globals_restore {
            if (1..=4).contains(&g.group) {
                let bit = 1u8 << (g.group - 1);
                if masks[g.family] & bit == 0 {
                    continue;
                }
            }
            rows += 1;

            self.store.reset_declared(g.var, g.ty, &g.dims, &g.init);
        }
        self.restore_rows = self.restore_rows.saturating_add(rows);
        if let Some(slot) = self.last_global_restore.get_mut(key) {
            *slot = Some(self.store.generation());
        }
        Ok(())
    }

    pub(crate) fn resize_1d(
        &mut self,
        var: VarRef,
        _ty: ElemType,
        new_len: usize,
    ) -> Result<(), VmError> {
        if new_len == 0 {
            self.store.resize_1d(var, 0)?;
            return Ok(());
        }
        self.store.resize_1d(var, new_len)?;
        Ok(())
    }

    pub(crate) fn shift_1d(&mut self, var: VarRef, pos: usize, push: bool) -> Result<(), VmError> {
        self.store.shift_1d(var, pos, push)?;
        Ok(())
    }
}
