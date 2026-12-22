use yu_diag::Boundary;

use crate::code;
use crate::diag;
use crate::expr::RawInstr;
use crate::expr::Slot;
use crate::expr::VarAccess;
use crate::expr::decode::decode_string_literal_with;
use crate::expr::evaluator::Evaluator;
use crate::expr::instr::malformed;
use crate::expr::instr::read_i64;
use crate::expr::instr::var_of;
use crate::expr::stack::binary;
use crate::expr::stack::binary_int;
use crate::expr::stack::int_of;
use crate::expr::stack::pop_val;
use crate::expr::stack::underflow;
use crate::value::Value;

impl<'a, A: VarAccess + ?Sized> Evaluator<'a, A> {
    pub(crate) fn step(&mut self, ins: &RawInstr, stack: &mut Vec<Slot>, is_last: bool) -> Result<(), yu_diag::Diag> {
        match ins.op {
            0x42 if ins.payload.len() == 1 => stack.push(Slot::Val(Value::Int(ins.payload[0] as i8 as i64))),
            0x57 if ins.payload.len() == 2 => stack
                .push(Slot::Val(Value::Int(
                    i16::from_le_bytes([ins.payload[0], ins.payload[1]]) as i64,
                ))),
            0x49 if ins.payload.len() == 4 => stack.push(Slot::Val(Value::Int(i32::from_le_bytes([
                ins.payload[0],
                ins.payload[1],
                ins.payload[2],
                ins.payload[3],
            ]) as i64))),
            0x4c if ins.payload.len() == 8 => stack.push(Slot::Val(Value::Int(read_i64(&ins.payload)?))),
            0x46 if ins.payload.len() == 8 => {
                let v = f64::from_bits(read_i64(&ins.payload)? as u64);

                stack.push(Slot::Val(if self.int_flavor {
                    Value::Int(crate::value::trunc_f64_to_i64(v))
                } else {
                    Value::Float(v)
                }));
            }
            0x4d => stack.push(Slot::Val(Value::Str(decode_string_literal_with(
                &ins.payload,
                self.codec,
            )?))),
            0x48 | 0x56 | 0x76 => {
                let r = var_of(ins).ok_or_else(|| malformed(ins, "the variable reference payload is not 3 bytes"))?;
                if ins.op == 0x48 {
                    let v = self.access.read(r, &[])?;

                    let v = if self.int_flavor {
                        match v {
                            Value::Float(f) => Value::Int(crate::value::trunc_f64_to_i64(f)),
                            other => other,
                        }
                    } else {
                        v
                    };
                    stack.push(Slot::Val(v));
                } else {
                    stack.push(Slot::Ref(r));
                }
            }
            0x29 => {
                let at = stack.iter().rposition(|s| matches!(s, Slot::Ref(_))).ok_or_else(|| {
                    diag::fatal(
                        code::rt::EXPR_MALFORMED,
                        Boundary::Script,
                        "array indexing has no variable reference (engine 0x1a5ea family)",
                    )
                })?;
                let var = match &stack[at] {
                    Slot::Ref(r) => *r,
                    Slot::Val(_) => unreachable!(),
                };
                let mut indices = smallvec::SmallVec::<[i64; 4]>::new();
                for slot in stack.iter().skip(at + 1) {
                    match slot {
                        Slot::Val(Value::Int(v)) => indices.push(*v),

                        Slot::Val(Value::Float(v)) if self.int_flavor => {
                            indices.push(crate::value::trunc_f64_to_i64(*v))
                        }
                        Slot::Val(other) => {
                            return Err(diag::fatal(
                                code::rt::VAR_TYPE,
                                Boundary::Script,
                                format!("array indices must be integers; got {}", other.type_name()),
                            ));
                        }
                        Slot::Ref(r) => {
                            return Err(diag::fatal(
                                code::rt::EXPR_MALFORMED,
                                Boundary::Script,
                                format!("array indices mix in a reference {}", r.display()),
                            ));
                        }
                    }
                }
                let v = self.access.read(var, &indices)?;
                stack.truncate(at);
                stack.push(Slot::Val(v));
            }
            0x2c => {}
            0x21 | 0x25 | 0x26 | 0x2a | 0x2b | 0x2d | 0x2f | 0x3c | 0x3d | 0x3e | 0x41 | 0x4f | 0x53 | 0x5a | 0x5e
            | 0x7c => {
                let mut concat_done = false;
                if ins.op == 0x2b {
                    let n = stack.len();
                    if n >= 2 {
                        let (left, right) = stack.split_at_mut(n - 1);
                        if let (Slot::Val(Value::Str(lhs)), Slot::Val(Value::Str(rhs_bytes))) =
                            (&mut left[n - 2], &right[0])
                        {
                            lhs.reserve(rhs_bytes.len());
                            lhs.extend_from_slice(rhs_bytes);
                            concat_done = true;
                        }
                    }
                    if concat_done {
                        stack.pop();
                    }
                }
                if concat_done {
                    return Ok(());
                }
                let rhs = match stack.pop() {
                    Some(Slot::Val(v)) => v,
                    Some(Slot::Ref(r)) => self.access.read(r, &[])?,
                    None => {
                        if is_last && stack.is_empty() {
                            return Ok(());
                        }
                        return Err(underflow(ins));
                    }
                };
                let lhs = match stack.pop() {
                    Some(Slot::Val(v)) => v,
                    Some(Slot::Ref(r)) => self.access.read(r, &[])?,
                    None => {
                        if is_last {
                            stack.push(Slot::Val(rhs));
                            return Ok(());
                        }
                        return Err(underflow(ins));
                    }
                };
                let v = if self.int_flavor {
                    binary_int(ins.op, &lhs, &rhs)?
                } else {
                    binary(ins.op, &lhs, &rhs)?
                };
                stack.push(Slot::Val(v));
            }
            0x52 => {
                let v = pop_val(stack, ins, self.access)?;

                let v = if self.int_flavor {
                    let n = int_of(&v).ok_or_else(|| {
                        diag::fatal(
                            code::rt::VAR_TYPE,
                            Boundary::Script,
                            format!("unary - needs a number; got {}", v.type_name()),
                        )
                    })?;
                    Value::Int(n.wrapping_neg())
                } else {
                    v.neg()?
                };
                stack.push(Slot::Val(v));
            }
            0x69 => {
                let v = pop_val(stack, ins, self.access)?;
                stack.push(Slot::Val(v.cast_to_int()?));
            }
            0x73 => {
                let v = pop_val(stack, ins, self.access)?;
                let out = match v {
                    Value::Str(bytes) => Value::Str(bytes),
                    other => other.cast_to_str()?,
                };
                stack.push(Slot::Val(out));
            }
            other => {
                return Err(diag::unimplemented(
                    code::rt::EXPR_UNSUPPORTED,
                    Boundary::Script,
                    format!(
                        "expression opcode {other:#04x} (window offset {}) is not evidenced/implemented",
                        ins.offset
                    ),
                ));
            }
        }
        Ok(())
    }
}
