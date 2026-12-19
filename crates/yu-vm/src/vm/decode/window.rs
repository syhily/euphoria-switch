use std::rc::Rc;

use yu_diag::Diag;
use yu_model::expr::Evaluator;
use yu_model::expr::LValue;
use yu_model::expr::VarAccess;
use yu_model::value::Value;

use crate::vm::CmdWindow;
use crate::vm::DECODE_CACHE_CAP;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::decode::DecodedWindow;
use crate::vm::decode::window_hash;
use crate::vm::vars::VmAccess;

impl Vm {
    pub(crate) fn decoded_window(&mut self, payload: &[u8]) -> Result<Rc<[yu_model::expr::RawInstr]>, Diag> {
        let key = window_hash(payload);
        if let Some(bucket) = self.decode_cache.get(&key)
            && let Some(hit) = bucket.iter().find(|entry| entry.payload.as_ref() == payload)
        {
            return Ok(Rc::clone(&hit.instrs));
        }
        let decoded: Rc<[yu_model::expr::RawInstr]> = yu_model::expr::decode(payload)?.into();
        if self.decode_cache_entries >= DECODE_CACHE_CAP {
            let target_buckets = (DECODE_CACHE_CAP / 4).max(1);
            let mut seen_buckets = 0usize;
            self.decode_cache.retain(|_, _| {
                seen_buckets += 1;
                seen_buckets <= target_buckets
            });
            self.decode_cache_entries = self.decode_cache.values().map(Vec::len).sum();
        }
        self.decode_cache.entry(key).or_default().push(DecodedWindow {
            payload: Box::from(payload),
            instrs: Rc::clone(&decoded),
        });
        self.decode_cache_entries += 1;
        Ok(decoded)
    }

    pub(crate) fn eval_window(&mut self, st: &ExecState, w: &CmdWindow) -> Result<Value, Diag> {
        if let Some(value) = &w.const_value {
            return Ok(value.clone());
        }
        if let Some(expr) = w.int_expr
            && let Some(value) = self.eval_int_expr(expr)
        {
            return Ok(Value::Int(value));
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
        if let Some(var) = yu_model::expr::single_value_var(instrs) {
            let mut access = VmAccess { vm: self, st };
            return access.read(var, &[]);
        }
        let mut stack = std::mem::take(&mut self.eval_scratch);
        let mut access = VmAccess { vm: self, st };
        let r = Evaluator::with_codec(&mut access, self.script_codec).eval_value_instrs(instrs, &mut stack);
        self.eval_scratch = stack;
        r
    }

    pub(crate) fn eval_window_int(&mut self, st: &ExecState, w: &CmdWindow) -> Result<i64, Diag> {
        if let Some(value) = &w.const_value {
            return value.to_int_param();
        }
        if let Some(expr) = w.int_expr
            && let Some(value) = self.eval_int_expr(expr)
        {
            return Ok(value);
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
        if let Some(var) = yu_model::expr::single_value_var(instrs) {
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

    pub(crate) fn eval_lvalue_window(&mut self, st: &ExecState, w: &CmdWindow) -> Result<LValue, Diag> {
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
        if let Some(var) = yu_model::expr::single_var(instrs) {
            return Ok(yu_model::expr::LValue {
                var,
                indices: smallvec::SmallVec::new(),
            });
        }
        let mut stack = std::mem::take(&mut self.eval_scratch);
        let mut access = VmAccess { vm: self, st };
        let r = Evaluator::with_codec(&mut access, self.script_codec).eval_lvalue_instrs_with(instrs, &mut stack);
        self.eval_scratch = stack;
        r
    }

    pub(crate) fn param_plan(&self, opcode: u8, slot: u8) -> (usize, yu_model::expr::ParamTy) {
        self.param_plans
            .get(usize::from(opcode))
            .and_then(|plan| plan.get(usize::from(slot)))
            .copied()
            .unwrap_or((1, yu_model::expr::ParamTy::Raw))
    }

    pub(crate) fn param_name(&self, opcode: u8, slot: u8) -> Option<String> {
        self.tables.boot.yscm.param(opcode, slot).map(|p| p.name.clone())
    }
}
