use yu_diag::Diag;
use yu_model::expr::Evaluator;
use yu_model::expr::VarAccess;
use yu_model::tables::VarRecord;
use yu_model::value::ElemType;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;

use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::decode::GlobalRestore;
use crate::vm::vars::VmAccess;

impl Vm {
    pub(crate) fn ysv_init_value(&mut self, r: &VarRecord, ty: ElemType, script_id: u32) -> Value {
        if let Some(raw) = r.str_init_bytes().filter(|_| r.str_init_needs_eval()) {
            return match self.eval_init_expr(raw, script_id) {
                Ok(v) => yu_model::expr::ParamTy::Str.coerce(v),
                Err(d) => {
                    self.report(d);
                    Value::Str(Vec::new())
                }
            };
        }
        r.init_value().unwrap_or_else(|| ty.default_value())
    }

    pub(crate) fn eval_init_expr(&mut self, raw: &[u8], script_id: u32) -> Result<Value, Diag> {
        let instrs = self.decoded_window(raw)?;
        if let Some(var) = yu_model::expr::single_value_var(&instrs) {
            let st = ExecState::new(script_id, 0);
            let mut access = VmAccess { vm: self, st: &st };
            return access.read(var, &[]);
        }
        let mut stack = std::mem::take(&mut self.eval_scratch);
        let st = ExecState::new(script_id, 0);
        let mut access = VmAccess { vm: self, st: &st };
        let r = Evaluator::with_codec(&mut access, self.script_codec).eval_value_instrs(&instrs, &mut stack);
        self.eval_scratch = stack;
        r
    }

    pub(crate) fn apply_global_initial_values(&mut self) {
        let sys_count = self.sys_count;
        let records: Vec<_> = self
            .tables
            .boot
            .vars
            .records
            .iter()
            .filter(|r| matches!(r.kind, 1 | 3))
            .cloned()
            .collect();
        for r in records {
            let Some(ty) = r.elem_type() else { continue };
            if r.var_id < sys_count {
                continue;
            }
            let dims: Vec<usize> = r.dims.iter().map(|&d| d as usize).collect();
            let init = self.ysv_init_value(&r, ty, 0);
            self.store
                .declare(VarRef::new(VarSpace::for_elem(ty), r.var_id), ty, &dims, &init);
        }
    }

    pub(crate) fn build_globals_restore(&mut self) -> Vec<GlobalRestore> {
        let sys_count = self.sys_count;
        let records: Vec<_> = self
            .tables
            .boot
            .vars
            .records
            .iter()
            .filter(|r| r.kind == 1 && r.var_id >= sys_count)
            .cloned()
            .collect();
        let mut out = Vec::with_capacity(records.len());
        for r in records {
            let Some(ty) = r.elem_type() else { continue };
            let init = self.ysv_init_value(&r, ty, 0);
            let family = match r.value_type {
                2 => 1,
                3 => 2,
                _ => 0,
            };
            out.push(GlobalRestore {
                var: VarRef::new(VarSpace::for_elem(ty), r.var_id),
                ty,
                dims: r.dims.iter().map(|&d| d as usize).collect(),
                init,
                group: r.group,
                family,
            });
        }
        out
    }

    pub(crate) fn apply_script_locals(&mut self, script_id: u32) {
        let records: Vec<_> = self.tables.boot.vars.locals_of(script_id as u16).cloned().collect();
        for r in records {
            let Some(ty) = r.elem_type() else { continue };
            let dims: Vec<usize> = r.dims.iter().map(|&d| d as usize).collect();
            let init = self.ysv_init_value(&r, ty, script_id);

            self.store
                .declare_if_absent(VarRef::new(VarSpace::for_elem(ty), r.var_id), ty, &dims, &init);
        }
    }
}
