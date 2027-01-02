use yu_model::event::ArgValue;
use yu_model::value::ElemType;
use yu_model::value::Value;

use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::handlers::char_ops::str_char_count;
use crate::vm::plan::CallArgExpr;
use crate::vm::plan::CgActPlan;
use crate::vm::plan::CgArg;
use crate::vm::plan::VarInfoKind;

#[derive(Clone, Debug)]
pub(crate) struct CompiledCgSpans {
    pub id_start: u32,
    pub id_len: u16,
    pub idno_start: u32,
    pub idno_len: u16,
    pub args_start: u32,
    pub args_len: u8,
    pub file_slot: u8,
}

impl Vm {
    fn eval_compiled_cg_arg_into(&self, st: &ExecState, script_id: u32, arg: &CgArg, dst: &mut ArgValue) -> Option<()> {
        let table = self.plans.compiled.get(script_id as usize)?.as_ref()?;
        macro_rules! reuse_str_buf {
            ($bytes:expr) => {{
                let bytes = $bytes;
                match &mut dst.value {
                    Value::Str(existing) => {
                        existing.clear();
                        existing.extend_from_slice(bytes);
                    }
                    other => *other = Value::Str(bytes.to_vec()),
                }
            }};
        }
        match arg.expr {
            CallArgExpr::Int(expr) => {
                let n = self.eval_expr_ref(st, script_id, expr)?;
                dst.value = Value::Int(n);
            }
            CallArgExpr::StrLit(span) => reuse_str_buf!(table.str_bytes(span)),
            CallArgExpr::StrVar(var) => {
                let bytes = self.store.scalar_str(var)?;
                reuse_str_buf!(bytes);
            }
            CallArgExpr::StrParts { start: ps, len: pl } => match &mut dst.value {
                Value::Str(buf) => {
                    if !self.eval_str_parts_into(st, script_id, ps, pl, buf) {
                        return None;
                    }
                }
                other => {
                    let mut tmp = Vec::new();
                    if !self.eval_str_parts_into(st, script_id, ps, pl, &mut tmp) {
                        return None;
                    }
                    *other = Value::Str(tmp);
                }
            },
        }
        match (arg.comp, &dst.value) {
            (2, Value::Int(n)) => dst.value = Value::Int(n.wrapping_neg()),
            (2, Value::Float(f)) => dst.value = Value::Float(-*f),
            _ => {}
        }
        dst.slot = arg.slot;
        dst.reference = None;
        dst.offset = matches!(arg.comp, 1 | 2);
        dst.compound = arg.comp;
        Some(())
    }

    #[inline]
    pub(crate) fn apply_compiled_varinfo(&mut self, st: &ExecState, script_id: u32, index: u32) -> bool {
        let plan = self.plans.compiled[script_id as usize]
            .as_ref()
            .expect("script compiled")
            .varinfos[index as usize];
        let result: i64 = match plan.kind {
            VarInfoKind::Type => {
                let Some((ty, _)) = self.store.shape(plan.set) else {
                    return false;
                };
                match ty {
                    ElemType::Int => 1,
                    ElemType::Float => 2,
                    ElemType::Str => 3,
                }
            }
            VarInfoKind::DimNum => {
                let Some((_, dims)) = self.store.shape(plan.set) else {
                    return false;
                };
                dims.len() as i64
            }
            VarInfoKind::DimSize(dim) => {
                let Some((_, dims)) = self.store.shape(plan.set) else {
                    return false;
                };
                let Some(&d) = dims.get(usize::from(dim)) else {
                    return false;
                };
                d as i64
            }
            VarInfoKind::Length => {
                let Some(bytes) = self.store.scalar_str(plan.set) else {
                    return false;
                };
                str_char_count(bytes) as i64
            }
            VarInfoKind::StrType => {
                let Some(bytes) = self.store.scalar_str(plan.set) else {
                    return false;
                };
                let Some(&first) = bytes.first() else {
                    return false;
                };
                if yu_format::codec::is_lead(first) { 2 } else { 1 }
            }
            VarInfoKind::SearchInt { needle, start } => {
                let Some(needle) = self.eval_expr_ref(st, script_id, needle) else {
                    return false;
                };
                let start = match start {
                    None => 0usize,
                    Some(expr) => {
                        let Some(n) = self.eval_expr_ref(st, script_id, expr) else {
                            return false;
                        };
                        n.max(0) as usize
                    }
                };
                let Some(found) = self.store.search_1d_int(plan.set, start, needle) else {
                    return false;
                };
                found.map_or(-1, |i| i as i64)
            }
            VarInfoKind::SearchStrLit { span, start } => {
                let start = match start {
                    None => 0usize,
                    Some(expr) => {
                        let Some(n) = self.eval_expr_ref(st, script_id, expr) else {
                            return false;
                        };
                        n.max(0) as usize
                    }
                };
                let table = self.plans.compiled[script_id as usize]
                    .as_ref()
                    .expect("script compiled");
                let Some(found) = self.store.search_1d_str(plan.set, start, table.str_bytes(span)) else {
                    return false;
                };
                found.map_or(-1, |i| i as i64)
            }
            VarInfoKind::SearchStrParts {
                parts_start,
                parts_len,
                start,
            } => {
                let start = match start {
                    None => 0usize,
                    Some(expr) => {
                        let Some(n) = self.eval_expr_ref(st, script_id, expr) else {
                            return false;
                        };
                        n.max(0) as usize
                    }
                };
                let mut scratch = std::mem::take(&mut self.scratch.str_scratch);
                let built = self.eval_str_parts_into(st, script_id, parts_start, parts_len, &mut scratch);
                let found = if built {
                    self.store.search_1d_str(plan.set, start, &scratch)
                } else {
                    None
                };
                self.scratch.str_scratch = scratch;
                let Some(found) = found else {
                    return false;
                };
                found.map_or(-1, |i| i as i64)
            }
        };
        if let Some(target) = plan.target
            && !self.store.write_scalar_int_op(target, 0, result)
        {
            return false;
        }
        true
    }

    #[inline]
    pub(crate) fn apply_compiled_cg(
        &mut self,
        st: &ExecState,
        script_id: u32,
        pc: u32,
        params: CompiledCgSpans,
    ) -> bool {
        let CompiledCgSpans {
            id_start,
            id_len,
            idno_start,
            idno_len,
            args_start,
            args_len,
            file_slot,
        } = params;
        if self.hosts.graphics_host.is_none() {
            return false;
        }
        let table = self.plans.compiled[script_id as usize]
            .as_ref()
            .expect("script compiled");
        let mut id_buf = std::mem::take(&mut self.scratch.str_scratch);
        let built = self.eval_str_parts_into(st, script_id, id_start, id_len as u8, &mut id_buf);
        let idno_value = if idno_len == 0 {
            Some(None)
        } else {
            self.eval_expr_stack_at(st, script_id, idno_start, idno_len).map(Some)
        };
        let mut args = std::mem::take(&mut self.scratch.domain_args_scratch);
        let count = usize::from(args_len);
        let ok = built
            && idno_value.is_some()
            && (|| -> Option<()> {
                let start = args_start as usize;
                for (i, arg) in table.cg_args[start..start + count].iter().enumerate() {
                    if i < args.len() {
                        self.eval_compiled_cg_arg_into(st, script_id, arg, &mut args[i])?;
                    } else {
                        let mut tmp = ArgValue::new(arg.slot, Value::Int(0));
                        self.eval_compiled_cg_arg_into(st, script_id, arg, &mut tmp)?;
                        args.push(tmp);
                    }
                }
                Some(())
            })()
            .is_some();
        if !ok {
            id_buf.clear();
            self.scratch.str_scratch = id_buf;
            self.scratch.domain_args_scratch = args;
            return false;
        }
        let used = &args[..count];
        self.note_cg_asset_size_slot(file_slot, used);
        let frame = self.clock.frame;
        if let Some(host) = self.hosts.graphics_host.as_mut() {
            host.apply_cg(&id_buf, idno_value.flatten(), used, frame, Some(script_id), Some(pc));
        }
        id_buf.clear();
        self.scratch.str_scratch = id_buf;
        self.scratch.domain_args_scratch = args;
        true
    }

    #[inline]
    pub(crate) fn apply_compiled_cgact(&mut self, st: &ExecState, script_id: u32, pc: u32, index: u32) -> bool {
        if self.hosts.graphics_host.is_none() {
            return false;
        }
        let Some(CgActPlan {
            id_starts,
            id_lens,
            id_slots,
            idno_starts,
            idno_lens,
            idno_slots,
            args_start,
            args_len,
        }) = self
            .plans
            .compiled
            .get(script_id as usize)
            .and_then(Option::as_ref)
            .and_then(|table| table.cgacts.get(index as usize))
            .copied()
        else {
            return false;
        };
        let mut id_bufs = std::mem::take(&mut self.scratch.cgact_id_scratch);
        for i in 0..4 {
            id_bufs[i].clear();
            if id_lens[i] != 0
                && !self.eval_str_parts_into(st, script_id, id_starts[i], id_lens[i] as u8, &mut id_bufs[i])
            {
                self.scratch.cgact_id_scratch = id_bufs;
                return false;
            }
        }
        let ids = std::array::from_fn(|i| (id_lens[i] != 0).then(|| id_bufs[i].as_slice()));
        let mut idnos = [None; 4];
        for i in 0..4 {
            if idno_lens[i] != 0 {
                let Some(value) = self.eval_expr_stack_at(st, script_id, idno_starts[i], idno_lens[i]) else {
                    self.scratch.cgact_id_scratch = id_bufs;
                    return false;
                };
                idnos[i] = Some(value);
            }
        }
        let mut args = std::mem::take(&mut self.scratch.domain_args_small);
        let count = usize::from(args_len);
        let ok = (|| -> Option<()> {
            let table = self.plans.compiled.get(script_id as usize)?.as_ref()?;
            let start = args_start as usize;
            for (i, arg) in table.cg_args[start..start + count].iter().enumerate() {
                if i < args.len() {
                    self.eval_compiled_cg_arg_into(st, script_id, arg, &mut args[i])?;
                } else {
                    let mut tmp = ArgValue::new(arg.slot, Value::Int(0));
                    self.eval_compiled_cg_arg_into(st, script_id, arg, &mut tmp)?;
                    args.push(tmp);
                }
            }
            Some(())
        })()
        .is_some();
        let used = &args[..count.min(args.len())];
        let valid = ok && count <= args.len() && !used.iter().any(|arg| arg.compound > 2);
        if valid {
            let call = yu_model::event::CgActCall {
                ids,
                id_slots,
                idnos,
                idno_slots,
                params: used,
                frame: self.clock.frame,
                script: Some(script_id),
                pc: Some(pc),
            };
            if valid {
                self.sync_vertical_text(st);
                if let Some(host) = self.hosts.graphics_host.as_mut() {
                    host.apply_cgact_prebound(&call);
                }
            }
        }
        self.scratch.domain_args_small = args;
        self.scratch.cgact_id_scratch = id_bufs;
        valid
    }
}
