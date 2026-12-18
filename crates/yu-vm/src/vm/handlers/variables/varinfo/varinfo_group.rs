use super::*;
impl Vm {
    pub(crate) fn op_varinfo(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let varinfo_names: &[String] = &cmd.param_names;
        let mut target: Option<crate::expr::LValue> = None;
        let mut set: Option<crate::expr::LValue> = None;
        let mut op: Option<(u8, i64)> = None;

        let sjis_inert = self.semantics().varinfo_sjis == crate::semantics::SjisCodeMode::Inert;

        let utf8_active = self.script_text_codec(st.script_id) == yu_format::Codec::Utf8;
        let mut inert_stub: Option<&'static str> = None;

        let mut flags: smallvec::SmallVec<[(u8, i64); 8]> = smallvec::SmallVec::new();
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            match w.rec.kind {
                0 => set = Some(self.eval_lvalue_window(st, w)?),
                1 => target = Some(self.eval_lvalue_window(st, w)?),
                slot => {
                    let v = self.eval_window_ref(st, w)?;
                    if let Some(n) = v.as_int() {
                        flags.push((slot, n));

                        let name = varinfo_names.get(usize::from(slot)).map(String::as_str);
                        let is_helper = matches!(name, Some("INT" | "FLT" | "STR" | "NO" | "NO2"))
                            || (name == Some("UTF8CODE") && !utf8_active)
                            || (sjis_inert && name == Some("SJISCODE"));
                        if n != 0 {
                            match name {
                                Some("SJISCODE") if sjis_inert => {
                                    inert_stub = Some("VARINFO.SJISCODE")
                                }
                                Some("UTF8CODE") if !utf8_active => {
                                    inert_stub = Some("VARINFO.UTF8CODE")
                                }

                                Some("NO2") => inert_stub = Some("VARINFO.NO2"),
                                _ => {}
                            }
                        }
                        if op.is_none() && n != 0 && !is_helper {
                            op = Some((slot, n));
                        }
                    }
                }
            }
        }
        let (slot, _) = match op {
            Some(op) => op,
            None => {
                if let Some(name) = inert_stub {
                    let detail = if name == "VARINFO.NO2" {
                        "VARINFO: NO2 is STRFIRST's end-index subordinate; when it appears alone\
                         no query entry; aligned to no-op (v555 REA 0x455200)"
                    } else {
                        "VARINFO: the official 0.495 handler does not read that slot (0x456050..0x456ae4 for \
                         0x68416f/0x684170 have zero references), aligned to no-op (no-manual; REA)"
                    };
                    self.report_aligned_stub(name, detail);
                    return Ok(StepOutcome::Continue);
                }
                return Err(diag::fatal(
                    code::rt::CMD_SLOT,
                    Boundary::Script,
                    "VARINFO has no query item (manual: give at least TYPE/LENGTH/DIMNUM/DIMSIZE*)",
                )
                .into());
            }
        };
        let set = set.ok_or_else(|| {
            diag::fatal(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "VARINFO missing SET (the queried variable)",
            )
        })?;
        let set_var = set.var;
        let mut shape_dims: smallvec::SmallVec<[usize; 8]> = smallvec::SmallVec::new();
        let shape_ty = match self.var_shape_into(set_var, &mut shape_dims) {
            Some(ty) => ty,
            None => {
                return Err(diag::unimplemented(
                    code::rt::VAR_UNDECLARED,
                    Boundary::Script,
                    format!(
                        "VARINFO queries the undeclared variable {}",
                        set_var.display()
                    ),
                )
                .into())
            }
        };
        let shape = (shape_ty, shape_dims.as_slice());

        let query = varinfo_names.get(usize::from(slot)).map(String::as_str);
        let mut result_val = match query {
            Some("TYPE") => Value::Int(match shape.0 {
                ElemType::Int => 1,
                ElemType::Float => 2,
                ElemType::Str => 3,
            }),
            Some("DIMNUM") => Value::Int(shape.1.len() as i64),

            Some(name) if name.starts_with("DIMSIZE") => {
                let k = match name.strip_prefix("DIMSIZE") {
                    None | Some("") => 1,
                    Some(digits) => digits.parse::<usize>().map_err(|_| {
                        diag::fatal(
                            code::rt::CMD_SLOT,
                            Boundary::Script,
                            format!("VARINFO: the dimension ordinal of argument `{name}` is unparseable"),
                        )
                    })?,
                };
                match shape.1.get(k - 1) {
                    Some(&d) => Value::Int(d as i64),
                    None => {
                        return Err(diag::fatal(
                            code::rt::VAR_SHAPE,
                            Boundary::Script,
                            format!("VARINFO {name} exceeds the dimension count {}", shape.1.len()),
                        )
                        .into())
                    }
                }
            }
            Some("LENGTH") => {
                let codec = self.script_text_codec(st.script_id);
                let bytes = self.read_string_var(st, set_var, &set.indices, "LENGTH")?;
                Value::Int(str_char_count_with(codec, &bytes) as i64)
            }

            Some("STRTYPE") => {
                let bytes = self.read_string_var(st, set_var, &set.indices, "STRTYPE")?;
                let Some(&first) = bytes.first() else {
                    return Err(diag::fatal(
                        code::rt::VAR_TYPE,
                        Boundary::Script,
                        "VARINFO STRTYPE: the string is empty (the official handler errors when the first byte is 0 \
                             0x18c4a and returns -1; REA 0x45674e)",
                    )
                    .into());
                };
                Value::Int(if self.script_text_codec(st.script_id).is_lead(first) {
                    2
                } else {
                    1
                })
            }

            Some("UTF8CODE") => {
                let bytes = self.read_string_var(st, set_var, &set.indices, "UTF8CODE")?;
                if bytes.is_empty() {
                    Value::Int(0)
                } else {
                    let width = yu_format::Codec::Utf8
                        .next_char(&bytes, 0)
                        .map_or(1, |(_, width)| width)
                        .min(bytes.len());
                    let mut code: i64 = 0;
                    for byte in &bytes[..width] {
                        code = (code << 8) | i64::from(*byte);
                    }
                    Value::Int(code)
                }
            }

            Some("SJISCODE") => {
                if self.semantics().varinfo_sjis == crate::semantics::SjisCodeMode::Inert {
                    self.report_aligned_stub(
                        "VARINFO.SJISCODE",
                        "the 0.495 handler does not read the SJISCODE slot (0x456050..0x456ae4 for \
                         0x68416f/0x684170 have zero references), aligned to no-op; v555 (ysc 555)\
                         computes the first-character code",
                    );
                    return Ok(StepOutcome::Continue);
                }
                let codec = self.script_text_codec(st.script_id);
                let lead_remap = self.sjis_lead_remap;
                let bytes = self.read_string_var(st, set_var, &set.indices, "SJISCODE")?;
                if bytes.is_empty() {
                    Value::Int(0)
                } else {
                    let first = bytes[0];
                    if codec.is_lead(first) {
                        if let Some(fake) = lead_remap {
                            Value::Int(i64::from(fake))
                        } else {
                            let trail = bytes.get(1).copied().unwrap_or(0);
                            Value::Int((i64::from(first) << 8) | i64::from(trail))
                        }
                    } else {
                        Value::Int(i64::from(first))
                    }
                }
            }

            Some("SEARCH") => {
                let need = array_needle(&varinfo_names, self, cmd, st, set_var)?;
                let (ty, dims) = shape;
                let (ty, dims) = (ty, dims.to_vec());
                if dims.len() != 1 {
                    return Err(diag::fatal(
                        code::rt::VAR_SHAPE,
                        Boundary::Script,
                        format!(
                            "VARINFO SEARCH supports one-dimensional arrays only; target has {} dimensions",
                            dims.len()
                        ),
                    )
                    .into());
                }

                let no_slot = varinfo_no_slot(&varinfo_names);
                let start = no_slot.and_then(|s| flags_get(&flags, s)).unwrap_or(0).max(0);
                let found = match &need {
                    Some(want) => self
                        .store
                        .search_1d(set_var, start as usize, want, ty)
                        .map(|index| index as i64)
                        .unwrap_or(-1),
                    None => -1,
                };
                Value::Int(found)
            }

            Some("STRFIRST") => {
                let (ty, dims) = shape;
                if ty != ElemType::Str || dims.len() != 1 {
                    return Err(diag::fatal(
                        code::rt::VAR_SHAPE,
                        Boundary::Script,
                        format!(
                            "VARINFO STRFIRST needs a one-dimensional string array; target {} = {}{:?}",
                            set_var.display(),
                            ty.as_str(),
                            dims
                        ),
                    )
                    .into());
                }
                let len = dims[0];
                if len == 0 {
                    Value::Int(0)
                } else {
                    let start = varinfo_slot(&varinfo_names, "NO")
                        .and_then(|s| flags_get(&flags, s))
                        .unwrap_or(0)
                        .max(0) as usize;
                    let end = varinfo_slot(&varinfo_names, "NO2")
                        .and_then(|s| flags_get(&flags, s))
                        .unwrap_or(len as i64 - 1)
                        .max(0) as usize;
                    let end = end.min(len - 1);
                    if start > end || start >= len {
                        Value::Int(0)
                    } else {
                        let mut best = start;
                        let mut best_val = self.read_var(st, set_var, &[best as i64])?;
                        for i in start + 1..=end {
                            let v = self.read_var(st, set_var, &[i as i64])?;
                            let better = match (&v, &best_val) {
                                (Value::Str(a), Value::Str(b)) => str_less_ci(a, b),
                                _ => false,
                            };
                            if better {
                                best = i;
                                best_val = v;
                            }
                        }
                        Value::Int(best as i64)
                    }
                }
            }
            other => {
                return Err(diag::unimplemented(
                    code::rt::CMD_UNIMPLEMENTED,
                    Boundary::Script,
                    format!(
                        "VARINFO argument `{}` (slot {slot}) is not implemented (no manual page / no REA evidence)",
                        other.unwrap_or("<not in the project ysc table>")
                    ),
                )
                .into())
            }
        };

        if let (Value::Int(n), Some(t)) = (&result_val, &target) {
            let tvar = self.canonical_var(t.var);
            if tvar.id >= self.sys_count
                && self.var_type(tvar) == Some(ElemType::Int)
                && self.store.write_int_op(tvar, &t.indices, 0, *n)
            {
                return Ok(StepOutcome::Continue);
            }
            if matches!(self.var_type(t.var), Some(ElemType::Float)) {
                result_val = Value::Float(*n as f64);
            }
        }
        if let Some(t) = target {
            self.write_target(st, &t, &result_val)?;
        }
        Ok(StepOutcome::Continue)
    }
}
