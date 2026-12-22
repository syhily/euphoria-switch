use yu_model::expr::Evaluator;
use yu_model::expr::VarAccess;
use yu_model::value::Value;
use yu_model::value::VarRef;

pub struct Fixed {
    pub scalar: Value,
    pub array: Vec<Value>,
}

impl VarAccess for Fixed {
    fn read(&mut self, var: VarRef, idx: &[i64]) -> Result<Value, yu_diag::Diag> {
        if idx.is_empty() {
            let _ = var;
            Ok(self.scalar.clone())
        } else {
            Ok(self.array.get(idx[0] as usize).cloned().unwrap_or(Value::Int(0)))
        }
    }
}

pub(super) fn ev(window: &[u8]) -> Result<Value, yu_diag::Diag> {
    let mut acc = Fixed {
        scalar: Value::Int(5),
        array: vec![Value::Int(10), Value::Int(20)],
    };
    let instrs = yu_model::expr::decode(window)?;
    Evaluator::new(&mut acc).eval_value_instrs(&instrs, &mut Vec::new())
}
