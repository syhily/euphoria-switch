use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::expr::LValue;
use yu_model::value::Value;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;

impl Vm {
    pub(crate) fn op_math(&mut self, st: &ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let mut target: Option<LValue> = None;
        let mut set_raw: Option<Value> = None;
        let mut set: f64 = 0.0;
        let mut set2: f64 = 0.0;
        let mut setstr: Option<Vec<u8>> = None;
        let mut flags: Vec<u8> = Vec::new();
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            match w.rec.kind {
                0 => target = Some(self.eval_lvalue_window(st, w)?),
                1 => {
                    let v = self.eval_window(st, w)?;
                    set = v.as_f64().unwrap_or(0.0);
                    set_raw = Some(v);
                }
                2 => set2 = self.eval_window(st, w)?.as_f64().unwrap_or(0.0),
                3 => {
                    if let Value::Str(b) = self.eval_window(st, w)? {
                        setstr = Some(b);
                    }
                }
                slot => {
                    let v = self.eval_window_ref(st, w)?;
                    if v.as_int().is_some() {
                        flags.push(slot);
                    }
                }
            }
        }
        let target = target.ok_or_else(|| diag::fatal(code::rt::CMD_SLOT, Boundary::Script, "MATH missing LET"))?;

        const MATH_CHAIN: [u8; 18] = [4, 7, 10, 5, 8, 6, 9, 13, 11, 12, 14, 15, 16, 17, 18, 19, 20, 21];
        let Some(slot) = MATH_CHAIN.into_iter().find(|s| flags.contains(s)) else {
            self.store.write(target.var, &target.indices, &Value::Float(set))?;
            return Ok(StepOutcome::Continue);
        };

        let fname = self.param_name(cmd.opcode, slot).unwrap_or_default();

        let r: Value = match fname.as_str() {
            "SIN" => Value::Float(set.sin()),
            "ASIN" => Value::Float(set.asin()),
            "SINH" => Value::Float(set.sinh()),
            "COS" => Value::Float(set.cos()),
            "ACOS" => Value::Float(set.acos()),
            "COSH" => Value::Float(set.cosh()),
            "TAN" => Value::Float(set.tan()),
            "ATAN" => Value::Float(set.atan()),
            "ATAN2" => Value::Float(set.atan2(set2)),
            "TANH" => Value::Float(set.tanh()),
            "SQRT" => Value::Float(set.sqrt()),
            "ABS" => match set_raw {
                Some(Value::Int(i)) => Value::Int(i.abs()),
                _ => Value::Float(set.abs()),
            },
            "EXP" => Value::Float(set.exp()),
            "LOG" => Value::Float(set.ln()),
            "LOG10" => Value::Float(set.log10()),
            "POW" => Value::Float(set.powf(set2)),
            "RND" => {
                let a = set.trunc() as i64;
                let b = set2.trunc() as i64;
                let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                let span = (hi as i128 - lo as i128 + 1) as u128;
                let r = if span == 0 {
                    0i128
                } else {
                    i128::from(self.rng.next_u32()) % i128::try_from(span).unwrap_or(i128::MAX)
                };
                Value::Int((lo as i128 + r) as i64)
            }
            "HASH" => Value::Int(i64::from(yu_format::key::crc32(setstr.as_deref().unwrap_or_default()))),
            other => {
                return Err(diag::fatal(
                    code::rt::CMD_SLOT,
                    Boundary::Script,
                    format!("MATH undeclared argument `{other}`"),
                )
                .into());
            }
        };
        self.store.write(target.var, &target.indices, &r)?;
        Ok(StepOutcome::Continue)
    }
}
