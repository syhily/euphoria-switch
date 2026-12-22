use yu_model::value::Value;
use yu_model::value::VarRef;

use crate::vm::ExecState;
use crate::vm::plan::expr::ExprOp;
use crate::vm::plan::int_binary;

#[derive(Clone, Copy)]
pub enum DirectExpr {
    Arg {
        slot: u8,
        ret: bool,
    },
    Index(VarRef, VarRef),
    IndexedBinary(VarRef, VarRef, u8, i32),
    Either(VarRef, VarRef, i32),
    SelectedCell {
        row: VarRef,
        col: i32,
        array: VarRef,
        selector: VarRef,
        expected: i32,
    },
    LoopOffset(VarRef, i32),
    Filter {
        index: Option<VarRef>,
        tags: VarRef,
        tag: i32,
        values: VarRef,
        a: VarRef,
        b: VarRef,
    },
    Binary(VarRef, u8, VarRef),
    Immediate(VarRef, u8, i32),
    Range {
        index: VarRef,
        value: VarRef,
        low: VarRef,
        high: VarRef,
    },
}

impl DirectExpr {
    pub fn lower(code: &[ExprOp]) -> Option<Self> {
        use ExprOp::Bin;
        use ExprOp::ConstI32;
        use ExprOp::LoadArr1;
        use ExprOp::LoadArr2;
        use ExprOp::LoadLc;
        use ExprOp::LoadPint;
        use ExprOp::LoadRint;
        use ExprOp::LoadVar;
        use ExprOp::Neg;

        match *code {
            [ConstI32(n @ 1..=16), op @ (LoadPint | LoadRint)] => Some(Self::Arg {
                slot: (n - 1) as u8,
                ret: matches!(op, LoadRint),
            }),
            [LoadVar(i), LoadArr1(arr), ConstI32(n), Bin(op)] => Some(Self::IndexedBinary(arr, i, op, n)),
            [
                LoadVar(a),
                ConstI32(x),
                Bin(0x3d),
                LoadVar(b),
                ConstI32(y),
                Bin(0x3d),
                Bin(0x7c),
            ] if x == y => Some(Self::Either(a, b, x)),
            [
                LoadVar(row),
                ConstI32(col),
                LoadArr2(array),
                LoadVar(selector),
                ConstI32(expected),
                Bin(0x3d),
                Bin(0x2a),
            ] => Some(Self::SelectedCell {
                row,
                col,
                array,
                selector,
                expected,
            }),
            [LoadVar(base), LoadLc, ConstI32(n), Bin(0x2d), Bin(0x2b)] => Some(Self::LoopOffset(base, n)),
            [
                i,
                LoadArr1(tags),
                ConstI32(tag),
                Bin(0x3d),
                j,
                LoadArr1(values),
                LoadVar(a),
                Bin(0x3d),
                k,
                LoadArr1(other),
                LoadVar(b),
                Bin(0x3d),
                Bin(0x7c),
                Bin(0x26),
            ] if values == other => {
                let index = match (i, j, k) {
                    (LoadLc, LoadLc, LoadLc) => None,
                    (LoadVar(x), LoadVar(y), LoadVar(z)) if x == y && y == z => Some(x),
                    _ => return None,
                };
                Some(Self::Filter {
                    index,
                    tags,
                    tag,
                    values,
                    a,
                    b,
                })
            }
            [LoadVar(i), LoadArr1(arr)] => Some(Self::Index(arr, i)),
            [LoadVar(a), LoadVar(b), Bin(op)] => Some(Self::Binary(a, op, b)),
            [LoadVar(a), ConstI32(b), Bin(op)] => Some(Self::Immediate(a, op, b)),
            [LoadVar(a), ConstI32(b), Neg, Bin(op)] => Some(Self::Immediate(a, op, b.checked_neg()?)),
            [
                LoadVar(index),
                LoadArr1(low),
                LoadVar(value),
                Bin(0x53),
                LoadVar(j),
                LoadArr1(high),
                LoadVar(v),
                Bin(0x5a),
                Bin(0x26),
            ] if index == j && value == v => Some(Self::Range {
                index,
                value,
                low,
                high,
            }),
            _ => None,
        }
    }

    #[inline]
    pub fn eval(self, store: &yu_model::value::VariableStore, st: &ExecState) -> Option<i64> {
        match self {
            Self::Arg { slot, ret } => {
                let frame = st.frames.last()?;
                match &(if ret { &frame.ret } else { &frame.args })[usize::from(slot)] {
                    None => Some(0),
                    Some(Value::Int(n)) => Some(*n),
                    _ => None,
                }
            }
            Self::IndexedBinary(arr, i, op, n) => Some(int_binary(
                op,
                store.array_int_1d(arr, store.scalar_int(i)?)?,
                i64::from(n),
            )),
            Self::Either(a, b, n) => {
                let lhs = store.scalar_int(a)?;
                let rhs = store.scalar_int(b)?;
                Some(i64::from(lhs == i64::from(n) || rhs == i64::from(n)))
            }
            Self::SelectedCell {
                row,
                col,
                array,
                selector,
                expected,
            } => {
                let cell = store.array_int_2d(array, store.scalar_int(row)?, i64::from(col))?;
                Some(if store.scalar_int(selector)? == i64::from(expected) {
                    cell
                } else {
                    0
                })
            }
            Self::LoopOffset(base, n) => Some(
                store
                    .scalar_int(base)?
                    .wrapping_add(st.loops.last().map_or(0, |l| l.counter))
                    .wrapping_sub(i64::from(n)),
            ),
            Self::Filter {
                index,
                tags,
                tag,
                values,
                a,
                b,
            } => {
                let i = match index {
                    Some(var) => store.scalar_int(var)?,
                    None => st.loops.last().map_or(0, |l| l.counter),
                };
                let actual = store.array_int_1d(tags, i)?;
                let value = store.array_int_1d(values, i)?;
                let lhs = store.scalar_int(a)?;
                let rhs = store.scalar_int(b)?;
                Some(i64::from(actual == i64::from(tag) && (value == lhs || value == rhs)))
            }
            Self::Index(arr, i) => store.array_int_1d(arr, store.scalar_int(i)?),
            Self::Binary(a, op, b) => Some(int_binary(op, store.scalar_int(a)?, store.scalar_int(b)?)),
            Self::Immediate(a, op, b) => Some(int_binary(op, store.scalar_int(a)?, i64::from(b))),
            Self::Range {
                index,
                value,
                low,
                high,
            } => {
                let i = store.scalar_int(index)?;
                let lo = store.array_int_1d(low, i)?;
                let x = store.scalar_int(value)?;
                let hi = store.array_int_1d(high, i)?;
                Some(i64::from(lo <= x && x <= hi))
            }
        }
    }
}
