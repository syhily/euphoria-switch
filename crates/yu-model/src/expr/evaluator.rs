use yu_diag::Boundary;

use crate::code;
use crate::diag;
use crate::expr::IndexExpr;
use crate::expr::LValue;
use crate::expr::RawInstr;
use crate::expr::SimpleExpr;
use crate::expr::Slot;
use crate::expr::VarAccess;
use crate::expr::decode::decode;
use crate::expr::decode::decode_pooled;
use crate::expr::instr::var_of;
use crate::expr::lvalue::LValuePlan;
use crate::expr::stack::binary;
use crate::value::Value;
pub struct Evaluator<'a, A: VarAccess + ?Sized = dyn VarAccess> {
    pub(crate) access: &'a mut A,
    pub(crate) codec: yu_format::Codec,

    pub(crate) int_flavor: bool,
}

impl<'a, A: VarAccess + ?Sized> Evaluator<'a, A> {
    pub fn new(access: &'a mut A) -> Self {
        Self {
            access,
            codec: yu_format::Codec::Cp932,
            int_flavor: false,
        }
    }

    pub fn with_codec(access: &'a mut A, codec: yu_format::Codec) -> Self {
        Self {
            access,
            codec,
            int_flavor: false,
        }
    }

    pub fn with_int_flavor(mut self) -> Self {
        self.int_flavor = true;
        self
    }

    pub fn eval_pooled(
        &mut self,
        window: &[u8],
        stack: &mut Vec<Slot>,
        instrs: &mut Vec<RawInstr>,
    ) -> Result<(), yu_diag::Diag> {
        decode_pooled(window, instrs)?;
        self.eval_instrs(instrs, stack)
    }

    pub fn eval_instrs(&mut self, instrs: &[RawInstr], stack: &mut Vec<Slot>) -> Result<(), yu_diag::Diag> {
        stack.clear();
        for (n, ins) in instrs.iter().enumerate() {
            self.step(ins, stack, n + 1 == instrs.len())?;
        }
        Ok(())
    }

    pub fn eval(&mut self, window: &[u8]) -> Result<Vec<Slot>, yu_diag::Diag> {
        let instrs = decode(window)?;
        let mut stack: Vec<Slot> = Vec::new();
        for (i, ins) in instrs.iter().enumerate() {
            self.step(ins, &mut stack, i + 1 == instrs.len())?;
        }
        Ok(stack)
    }

    pub fn eval_value_pooled(
        &mut self,
        window: &[u8],
        stack: &mut Vec<Slot>,
        instrs: &mut Vec<RawInstr>,
    ) -> Result<Value, yu_diag::Diag> {
        decode_pooled(window, instrs)?;
        self.eval_value_instrs(instrs, stack)
    }

    pub fn eval_value_instrs(&mut self, instrs: &[RawInstr], stack: &mut Vec<Slot>) -> Result<Value, yu_diag::Diag> {
        self.eval_instrs(instrs, stack)?;
        match stack.pop() {
            Some(Slot::Val(v)) => Ok(v),
            Some(Slot::Ref(r)) => Err(diag::fatal(
                code::rt::EXPR_MALFORMED,
                Boundary::Script,
                format!(
                    "the evaluation result is a referenced variable slot ({}), not a value",
                    r.display()
                ),
            )),
            None => Err(diag::fatal(
                code::rt::EXPR_MALFORMED,
                Boundary::Script,
                "empty expression (no result)",
            )),
        }
    }

    pub fn eval_value(&mut self, window: &[u8]) -> Result<Value, yu_diag::Diag> {
        let mut stack = self.eval(window)?;
        match stack.pop() {
            Some(Slot::Val(v)) => Ok(v),
            Some(Slot::Ref(r)) => Err(diag::fatal(
                code::rt::EXPR_MALFORMED,
                Boundary::Script,
                format!(
                    "the expression ends with a variable reference {}; a value is required here",
                    r.display()
                ),
            )),
            None => Err(diag::fatal(
                code::rt::EXPR_MALFORMED,
                Boundary::Script,
                "the expression window is empty",
            )),
        }
    }

    pub fn eval_lvalue(&mut self, window: &[u8]) -> Result<LValue, yu_diag::Diag> {
        let instrs = decode(window)?;
        self.eval_lvalue_instrs(&instrs)
    }

    pub fn eval_lvalue_instrs(&mut self, instrs: &[RawInstr]) -> Result<LValue, yu_diag::Diag> {
        let mut stack = Vec::new();
        self.eval_lvalue_instrs_with(instrs, &mut stack)
    }

    pub fn eval_lvalue_instrs_with(
        &mut self,
        instrs: &[RawInstr],
        stack: &mut Vec<Slot>,
    ) -> Result<LValue, yu_diag::Diag> {
        stack.clear();
        if instrs.is_empty() {
            return Err(diag::fatal(
                code::rt::EXPR_MALFORMED,
                Boundary::Script,
                "the lvalue window is empty",
            ));
        }

        if instrs.len() == 1 {
            if let Some(r) = var_of(&instrs[0]) {
                return Ok(LValue {
                    var: r,
                    indices: smallvec::SmallVec::new(),
                });
            }
        }

        let body: &[RawInstr] = match instrs.last() {
            Some(last) if last.op == 0x29 => &instrs[..instrs.len() - 1],
            _ => instrs,
        };
        for ins in body {
            if matches!(ins.op, 0x56 | 0x76) {
                let r = var_of(ins).ok_or_else(|| {
                    diag::fatal(
                        code::rt::EXPR_MALFORMED,
                        Boundary::Script,
                        "the variable reference payload is not 3 bytes",
                    )
                })?;
                stack.push(Slot::Ref(r));
                continue;
            }
            self.step(ins, stack, false)?;
        }
        let at = stack.iter().position(|s| matches!(s, Slot::Ref(_))).ok_or_else(|| {
            diag::fatal(
                code::rt::EXPR_MALFORMED,
                Boundary::Script,
                "the lvalue window has no variable reference",
            )
        })?;
        let mut indices = smallvec::SmallVec::<[i64; 4]>::new();
        for slot in stack.iter().skip(at + 1) {
            match slot {
                Slot::Val(Value::Int(v)) => indices.push(*v),
                Slot::Val(other) => {
                    return Err(diag::fatal(
                        code::rt::VAR_TYPE,
                        Boundary::Script,
                        format!("indices must be integers; got {}", other.type_name()),
                    ));
                }
                Slot::Ref(r) => {
                    return Err(diag::fatal(
                        code::rt::EXPR_MALFORMED,
                        Boundary::Script,
                        format!("the index list mixes in a variable reference {}", r.display()),
                    ));
                }
            }
        }
        let var = match &stack[at] {
            Slot::Ref(r) => *r,
            Slot::Val(_) => unreachable!("at is determined by the Ref position"),
        };
        Ok(LValue { var, indices })
    }

    pub fn eval_simple(&mut self, expr: &SimpleExpr) -> Result<Value, yu_diag::Diag> {
        match *expr {
            SimpleExpr::Const(value) => Ok(Value::Int(value)),
            SimpleExpr::Var(var) => match self.access.read_scalar_int(var)? {
                Some(value) => Ok(Value::Int(value)),
                None => self.access.read(var, &[]),
            },
            SimpleExpr::VarOpConst { var, op, value } => {
                let lhs = match self.access.read_scalar_int(var)? {
                    Some(value) => Value::Int(value),
                    None => self.access.read(var, &[])?,
                };
                binary(op, &lhs, &Value::Int(value))
            }
            SimpleExpr::ConstOpVar { value, op, var } => {
                let rhs = match self.access.read_scalar_int(var)? {
                    Some(value) => Value::Int(value),
                    None => self.access.read(var, &[])?,
                };
                binary(op, &Value::Int(value), &rhs)
            }
            SimpleExpr::VarOpVar { lhs, op, rhs } => {
                let a = match self.access.read_scalar_int(lhs)? {
                    Some(value) => Value::Int(value),
                    None => self.access.read(lhs, &[])?,
                };
                let b = match self.access.read_scalar_int(rhs)? {
                    Some(value) => Value::Int(value),
                    None => self.access.read(rhs, &[])?,
                };
                binary(op, &a, &b)
            }
        }
    }

    pub fn eval_lvalue_plan(&mut self, plan: &LValuePlan) -> Result<LValue, yu_diag::Diag> {
        let mut values: smallvec::SmallVec<[Value; 4]> = smallvec::SmallVec::new();
        for expr in &plan.indices {
            values.push(match *expr {
                IndexExpr::Const(v) => Value::Int(v),
                IndexExpr::Var(var) => match self.access.read_scalar_int(var)? {
                    Some(value) => Value::Int(value),
                    None => self.access.read(var, &[])?,
                },
                IndexExpr::VarOpConst { var, op, value } => {
                    let lhs = match self.access.read_scalar_int(var)? {
                        Some(value) => Value::Int(value),
                        None => self.access.read(var, &[])?,
                    };
                    binary(op, &lhs, &Value::Int(value))?
                }
            });
        }
        let mut indices = smallvec::SmallVec::<[i64; 4]>::new();
        for value in values {
            match value {
                Value::Int(v) => indices.push(v),
                other => {
                    return Err(diag::fatal(
                        code::rt::VAR_TYPE,
                        Boundary::Script,
                        format!("indices must be integers; got {}", other.type_name()),
                    ));
                }
            }
        }
        Ok(LValue { var: plan.var, indices })
    }
}
