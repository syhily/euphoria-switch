mod assign_plan;
mod call_flow;
mod complex;
mod loops;
mod op;

use crate::VarSpace;
use crate::expr::RawInstr;
use crate::value::VarRef;
use crate::vm::ExecState;
use crate::vm::handlers::NEST_LIMIT;
use crate::vm::plan::Op;
use crate::vm::plan::Plan;

pub fn fuse_if_end_ops(ops: &mut [Op]) {
    for pc in 0..ops.len() {
        let Plan::If { else_pc: 0, end_pc, .. } = ops[pc].plan else {
            continue;
        };
        if end_pc as usize <= pc {
            continue;
        }
        if let Some(&Op {
            plan: Plan::IfEnd,
            opcode,
        }) = ops.get(end_pc as usize)
        {
            if let Plan::If { fused_end_opcode, .. } = &mut ops[pc].plan {
                *fused_end_opcode = opcode;
            }
        }
    }
}

#[inline]
pub fn skip_fused_if_end(
    st: &mut ExecState,
    command_hits: &mut super::super::CommandHits,
    extra: &mut Option<usize>,
    end_pc: u32,
    fused_end_opcode: u8,
) -> bool {
    if fused_end_opcode == 0 {
        return false;
    }
    let Some(extra) = extra else { return false };
    if st.pc != end_pc {
        if st.if_stack.len() >= NEST_LIMIT {
            return false;
        }
        *extra += 1;
        st.base_a = st.if_stack.len() as u8;
    }
    st.pc = end_pc + 1;
    command_hits.add(fused_end_opcode, 1);
    true
}

#[inline]
pub fn push_i64_decimal(buf: &mut Vec<u8>, value: i64) {
    if value == 0 {
        buf.push(b'0');
        return;
    }
    let mut tmp = [0u8; 24];
    let mut pos = tmp.len();
    let neg = value < 0;
    let mut n = value.unsigned_abs();
    while n > 0 {
        pos -= 1;
        tmp[pos] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    if neg {
        pos -= 1;
        tmp[pos] = b'-';
    }
    buf.extend_from_slice(&tmp[pos..]);
}

#[inline]
pub fn var_of_instr(ins: &RawInstr) -> Option<VarRef> {
    if ins.payload.len() != 3 {
        return None;
    }
    Some(VarRef {
        space: VarSpace::from_prefix(ins.payload[0]),
        id: u16::from_le_bytes([ins.payload[1], ins.payload[2]]),
    })
}

#[inline]
pub fn int_binary(op: u8, lhs: i64, rhs: i64) -> i64 {
    match op {
        0x21 => i64::from(lhs != rhs),
        0x25 => {
            if rhs == 0 {
                0
            } else {
                lhs.wrapping_rem(rhs)
            }
        }
        0x26 => i64::from(lhs != 0 && rhs != 0),
        0x2a => lhs.wrapping_mul(rhs),
        0x2b => lhs.wrapping_add(rhs),
        0x2d => lhs.wrapping_sub(rhs),
        0x2f => {
            if rhs == 0 {
                0
            } else {
                lhs.wrapping_div(rhs)
            }
        }
        0x3c => i64::from(lhs < rhs),
        0x3d => i64::from(lhs == rhs),
        0x3e => i64::from(lhs > rhs),
        0x41 => lhs & rhs,
        0x4f => lhs | rhs,
        0x53 => i64::from(lhs <= rhs),
        0x5a => i64::from(lhs >= rhs),
        0x5e => lhs ^ rhs,
        0x7c => i64::from(lhs != 0 || rhs != 0),
        _ => 0,
    }
}
