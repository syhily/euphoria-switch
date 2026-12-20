use crate::vm::plan::ExprOp;
use crate::vm::plan::Op;
use crate::vm::plan::Plan;
use crate::vm::plan::RowCopy;
use crate::vm::plan::ScriptBuilder;
use crate::vm::plan::aot::Reg;
use crate::vm::plan::aot::Sink;
use crate::vm::plan::aot::lower;
use crate::vm::plan::aot::rows::clear_rows;
use crate::vm::plan::aot::rows::descending_rows;

#[derive(Debug, PartialEq, Eq)]
pub struct Statement {
    pub opcode: u8,
    pub regs: Vec<Reg>,
    pub result: usize,
    pub sink: Sink,
}

pub(super) fn structured_loop(ops: &[Op], exprs: &[ExprOp], pc: usize) -> Option<Vec<Statement>> {
    let Plan::Loop { end_pc, .. } = ops.get(pc)?.plan else {
        return None;
    };
    let end = end_pc as usize;
    if !(2..=96).contains(&end.checked_sub(pc)?) {
        return None;
    }
    let mut body = Vec::with_capacity(end - pc + 1);
    let mut closes = Vec::new();
    let mut loops = vec![(end, 0usize)];
    for (i, &op) in ops.get(pc..=end)?.iter().enumerate() {
        let mut stmt = lower(op, exprs).unwrap_or(Statement {
            opcode: op.opcode,
            regs: Vec::new(),
            result: 0,
            sink: Sink::Barrier,
        });
        let here = pc + i;
        let bound = closes.last().copied().unwrap_or(end).min(loops.last()?.0);
        match stmt.sink {
            Sink::Loop(_) if here == pc => {}
            Sink::Loop(inner_end) if (inner_end as usize) > here && (inner_end as usize) < end => {
                loops.push((inner_end as usize, closes.len()));
            }
            Sink::EndLoop
                if loops
                    .last()
                    .is_some_and(|&(loop_end, if_depth)| loop_end == here && closes.len() == if_depth) =>
            {
                loops.pop();
            }
            _ if here == end => return None,
            Sink::Branch(0, target, opcode) if opcode != 0 && (target as usize) > here && (target as usize) < bound => {
                closes.push(target as usize)
            }
            Sink::Branch(_, target, _) if (target as usize) > here && (target as usize) < bound => {
                closes.push(target as usize);
            }
            Sink::EndIf if closes.pop() == Some(here) => {}
            Sink::Declare(..)
            | Sink::Assign(..)
            | Sink::Array(..)
            | Sink::StrArray { .. }
            | Sink::Shift(..)
            | Sink::DeclareFloat(..)
            | Sink::StrLit { .. }
            | Sink::StrVar { .. }
            | Sink::Noop
            | Sink::ElseAlways
            | Sink::StrParts { .. }
            | Sink::Cg { .. }
            | Sink::CgAct(_)
            | Sink::VarInfo(_)
            | Sink::Else(..)
            | Sink::Blend
            | Sink::Call(..)
            | Sink::Return(..) => {}
            Sink::Loop(_) | Sink::EndLoop | Sink::EndIf => return None,
            _ => stmt.sink = Sink::Barrier,
        }
        body.push(stmt);
    }
    Some(body)
}

pub fn loop_segments(body: &[Statement]) -> Vec<(usize, usize)> {
    let mut segments = Vec::new();
    let mut start = None;
    for (i, stmt) in body.iter().enumerate().skip(1) {
        if stmt.sink == Sink::Barrier {
            if let Some(start) = start.take() {
                segments.push((start, i));
            }
            continue;
        }
        if stmt.sink == Sink::EndLoop
            && let Some(begin) = start.take()
            && begin != i
        {
            segments.push((begin, i));
        }
        let begin = *start.get_or_insert(i);
        if matches!(
            stmt.sink,
            Sink::Branch(..)
                | Sink::Else(..)
                | Sink::Blend
                | Sink::Loop(..)
                | Sink::EndLoop
                | Sink::Call(..)
                | Sink::Return(..)
        ) {
            segments.push((begin, i + 1));
            start = None;
        }
    }
    if let Some(start) = start {
        segments.push((start, body.len()));
    }
    segments
}

pub fn loop_frames(pc: usize, body: &[Statement]) -> Vec<Option<(u32, u32)>> {
    let Sink::Loop(end) = body[0].sink else {
        return vec![None; body.len()];
    };
    let mut frames = vec![None; body.len()];
    let mut stack = vec![(pc as u32 + 1, end)];
    for (i, stmt) in body.iter().enumerate().skip(1) {
        frames[i] = stack.last().copied();
        match stmt.sink {
            Sink::Loop(end) => stack.push((pc as u32 + i as u32 + 1, end)),
            Sink::EndLoop => {
                stack.pop();
            }
            _ => {}
        }
    }
    frames
}

pub fn guarded_scan(ops: &[Op], exprs: &[ExprOp], pc: usize) -> Option<Statement> {
    let Plan::Loop { end_pc: end, .. } = ops.get(pc)?.plan else {
        return None;
    };
    let tail = end as usize;
    if tail < pc + 4 || !matches!(ops.get(tail)?.plan, Plan::LoopEnd) || !matches!(ops[tail - 1].plan, Plan::IfEnd) {
        return None;
    }
    let first = lower(ops[pc + 1], exprs)?;
    let (counter, guard) = match first.sink {
        Sink::Assign(id, 0) if first.regs == [Reg::Counter] && tail >= pc + 5 => {
            (Some((id, first.opcode)), lower(ops[pc + 2], exprs)?)
        }
        _ => (None, first),
    };
    let Sink::Branch(0, close, fused) = guard.sink else {
        return None;
    };
    if close != end - 1 || fused == 0 || fused != ops[tail - 1].opcode {
        return None;
    }
    let (array, op, constant) = match guard.regs.as_slice() {
        [Reg::Counter, Reg::Index(v, 0), Reg::Imm(n), Reg::Binary(op, 1, 2)] => (*v, *op, Some(*n)),
        [Reg::Load(id), Reg::Index(v, 0), Reg::Imm(n), Reg::Binary(op, 1, 2)]
            if counter.is_some_and(|(var, _)| var == *id) =>
        {
            (*v, *op, Some(*n))
        }
        [
            Reg::Imm(0),
            Reg::Index(a, 0),
            Reg::Counter,
            Reg::Index(b, 2),
            Reg::Binary(op, 1, 3),
        ] if a == b => (*a, *op, None),
        _ => return None,
    };
    if !matches!(op, 0x21 | 0x3c | 0x3d | 0x3e | 0x53 | 0x5a) || guard.result + 1 != guard.regs.len() {
        return None;
    }
    let mut head = lower(ops[pc], exprs)?;
    head.sink = Sink::Scan {
        end,
        counter,
        array,
        op,
        constant,
        hits: [guard.opcode, fused, ops[tail].opcode],
    };
    Some(head)
}

pub fn local_return_sites(id: u32, ops: &[Op], builder: &ScriptBuilder) -> std::collections::BTreeSet<usize> {
    ops.iter()
        .enumerate()
        .filter_map(|(pc, op)| {
            let Plan::Gosub(index) = op.plan else {
                return None;
            };
            let call = builder.calls.get(index as usize)?;
            (call.target.script_id == id).then_some(pc + 1)
        })
        .collect()
}

pub fn if_control_ends(ops: &[Op]) -> std::collections::BTreeMap<usize, usize> {
    let mut ends = std::collections::BTreeMap::new();
    let mut stack = Vec::new();
    for (pc, op) in ops.iter().enumerate() {
        match op.plan {
            Plan::If { end_pc, .. } => stack.push(end_pc as usize),
            Plan::IfEnd => {
                stack.pop();
            }
            Plan::ElseCond { .. } | Plan::IfBlend => {
                if let Some(&end) = stack.last() {
                    ends.insert(pc, end);
                }
            }
            _ => {}
        }
    }
    ends
}

pub fn native_block(ops: &[Op], builder: &ScriptBuilder, rows: &[RowCopy], pc: usize) -> Vec<Statement> {
    if let Some(head) = descending_rows(ops, &builder.exprs, rows, pc) {
        return vec![head];
    }
    if let Some(head) = clear_rows(ops, builder, pc) {
        return vec![head];
    }
    block(ops, &builder.exprs, pc)
}

pub fn block(ops: &[Op], exprs: &[ExprOp], pc: usize) -> Vec<Statement> {
    if let Some(head) = guarded_scan(ops, exprs, pc) {
        return vec![head];
    }
    if let Some(body) = structured_loop(ops, exprs, pc) {
        return body;
    }
    let mut out = Vec::new();
    for &op in ops.iter().skip(pc).take(24) {
        if !out.is_empty() && matches!(op.plan, Plan::Loop { .. }) {
            break;
        }
        let Some(stmt) = lower(op, exprs) else { break };
        let end = !matches!(
            stmt.sink,
            Sink::Declare(..)
                | Sink::Assign(..)
                | Sink::Array(..)
                | Sink::StrArray { .. }
                | Sink::Shift(..)
                | Sink::DeclareFloat(..)
                | Sink::StrLit { .. }
                | Sink::StrVar { .. }
                | Sink::Noop
                | Sink::ElseAlways
                | Sink::StrParts { .. }
                | Sink::Cg { .. }
                | Sink::CgAct(_)
                | Sink::VarInfo(_)
                | Sink::EndIf
        );
        out.push(stmt);
        if end {
            break;
        }
    }
    out
}

pub(super) fn is_loop(body: &[Statement]) -> bool {
    matches!(body.first().map(|s| &s.sink), Some(Sink::Loop(_)))
        && matches!(body.last().map(|s| &s.sink), Some(Sink::EndLoop))
}
