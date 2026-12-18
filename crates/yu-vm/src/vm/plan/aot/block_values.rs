use super::*;

#[cfg(not(target_os = "horizon"))]
impl BlockValues {
    pub(super) fn operand(reg: &Reg, ids: &[usize]) -> Reg {
        match *reg {
            Reg::Index(v, a) => Reg::Index(v, ids[a]),
            Reg::Cell(v, a, b) => Reg::Cell(v, ids[a], ids[b]),
            Reg::Binary(op, a, b) => Reg::Binary(op, ids[a], ids[b]),
            Reg::Negate(a) => Reg::Negate(ids[a]),
            Reg::StrArgEq(which, i, span, ne) => Reg::StrArgEq(which, ids[i], span, ne),
            Reg::StrArrEq(arr, i, var, ne) => Reg::StrArrEq(arr, ids[i], var, ne),
            Reg::StrArrLit(arr, i, span, ne) => Reg::StrArrLit(arr, ids[i], span, ne),
            Reg::Input(i) => Reg::Input(ids[i]),
            _ => reg.clone(),
        }
    }

    pub fn commit(&mut self, sink: &Sink, ids: &[usize], result: usize) {
        self.live.retain(|key, _| !matches!(key, Reg::SysInt(_)));
        match *sink {
            Sink::Declare(v)
            | Sink::Assign(v, _)
            | Sink::Array(v, ..)
            | Sink::Shift(v, false, _) => {
                self.live.retain(|key, _| {
                    !matches!(
                        key,
                        Reg::Load(id) | Reg::Index(id, _) | Reg::Cell(id, ..) | Reg::SysInt(id)
                            if *id == v
                    ) && !matches!(key, Reg::StrArrEq(arr, ..) | Reg::StrArrLit(arr, ..) if *arr == v)
                });
                let stored = match sink {
                    Sink::Declare(_) | Sink::Assign(_, 0) => Reg::Load(v),
                    Sink::Array(_, 0, indices) => match indices.as_slice() {
                        [a] => Reg::Index(v, ids[*a]),
                        [a, b] => Reg::Cell(v, ids[*a], ids[*b]),
                        _ => return,
                    },
                    _ => return,
                };
                self.live.insert(stored, ids[result]);
            }
            Sink::Shift(v, true, _) => {
                self.live
                    .retain(|key, _| !matches!(key, Reg::StrArrEq(arr, _, var, _) if *arr == v || *var == v));
                self.live
                    .retain(|key, _| !matches!(key, Reg::StrArrLit(arr, ..) if *arr == v));
            }
            _ => self.live.clear(),
        }
    }
}

pub(super) fn clear_rows(ops: &[Op], builder: &ScriptBuilder, pc: usize) -> Option<Statement> {
    let Plan::Loop { end_pc, .. } = ops.get(pc)?.plan else {
        return None;
    };
    if end_pc as usize != pc + 9 {
        return None;
    }
    let body = ops.get(pc..=end_pc as usize)?;
    let mut head = lower(body[0], &builder.exprs)?;
    let row = lower(body[1], &builder.exprs)?;
    let Sink::Assign(counter, 0) = row.sink else {
        return None;
    };
    let flag = lower(body[2], &builder.exprs)?;
    let Sink::Array(flags, 0, indices) = flag.sink else {
        return None;
    };
    if row.regs != [Reg::Counter]
        || flag.result != 3
        || indices != [2]
        || flag.regs
            != [
                Reg::Load(counter),
                Reg::Imm(1),
                Reg::Binary(0x2d, 0, 1),
                Reg::Imm(0),
            ]
    {
        return None;
    }
    let hits = [body[1].opcode, body[0].opcode, body[9].opcode];
    if body[2].opcode != hits[0] || !matches!(body[9].plan, Plan::LoopEnd) {
        return None;
    }
    let fill = |i: usize| {
        let Plan::LoopFill(index) = body[i].plan else {
            return None;
        };
        let p = builder.loop_fills.get(index as usize)?;
        let (Some(ExprRef::Code { start, len: 3 }), ExprRef::Const(cols @ 1..)) = (p.row, p.limit)
        else {
            return None;
        };
        let start = start as usize;
        if !matches!(builder.exprs.get(start..start+3)?, [ExprOp::LoadVar(v), ExprOp::ConstI32(1), ExprOp::Bin(0x2d)] if *v == VarRef::new(VarSpace::At,counter))
            || p.lc_offset != 0
            || [p.let_opcode, body[i].opcode, p.loopend_opcode] != hits
            || !matches!(body[i + 2].plan, Plan::LoopEnd)
        {
            return None;
        }
        Some((p, cols))
    };
    let (ints, cols) = fill(3)?;
    let (strings, n) = fill(6)?;
    let LoopFillValue::Str(span) = strings.value else {
        return None;
    };
    if cols != n
        || ints.var.space != VarSpace::At
        || strings.var.space != VarSpace::Dollar
        || !matches!(ints.value, LoopFillValue::Int(0))
        || builder.str_spans.get(span as usize)?.1 != 0
    {
        return None;
    }
    head.sink = Sink::ClearRows {
        ids: [counter, flags, ints.var.id, strings.var.id],
        cols,
        hits,
    };
    Some(head)
}

pub(super) fn descending_rows(
    ops: &[Op],
    exprs: &[ExprOp],
    rows: &[RowCopy],
    pc: usize,
) -> Option<Statement> {
    let Plan::Loop { end_pc: end, .. } = ops.get(pc)?.plan else {
        return None;
    };
    let body = ops.get(pc..=end as usize)?;
    if body.len() < 8 || !matches!(body.last()?.plan, Plan::LoopEnd) {
        return None;
    }
    let inner = match body[3].plan {
        Plan::RowCopy(index) => rows.get(index as usize)?.clone(),
        Plan::Loop { .. } => row_copy_plan(ops, exprs, pc + 3)?,
        _ => return None,
    };
    if inner.end_pc.checked_add(1)? != end || inner.arrays.len() > 64 {
        return None;
    }
    let src = lower(body[1], exprs)?;
    let dst = lower(body[2], exprs)?;
    let [Reg::Load(base), Reg::Counter, Reg::Binary(0x2d, 0, 1), Reg::Imm(1), Reg::Binary(0x2b, 2, 3)] =
        src.regs.as_slice()
    else {
        return None;
    };
    let indices = [inner.src, inner.dst, inner.column];
    if src.result != 4
        || dst.result != 5
        || dst.regs.len() != 6
        || dst.regs[..5] != src.regs
        || dst.regs[5] != Reg::Binary(0x2b, 4, 3)
        || src.sink != Sink::Assign(inner.src.id, 0)
        || dst.sink != Sink::Assign(inner.dst.id, 0)
        || indices
            .iter()
            .any(|v| v.space != VarSpace::At || v.id == *base)
        || inner.src == inner.dst
        || inner
            .arrays
            .iter()
            .enumerate()
            .any(|(i, v)| v.space != VarSpace::At || inner.arrays[..i].contains(v))
    {
        return None;
    }
    let hits = [body[1].opcode, body[0].opcode, body.last()?.opcode];
    if body[3].opcode != hits[1]
        || body[body.len() - 2].opcode != hits[2]
        || body[2].opcode != hits[0]
        || body[4..body.len() - 2]
            .iter()
            .any(|op| op.opcode != hits[0])
    {
        return None;
    }
    let mut head = lower(body[0], exprs)?;
    head.sink = Sink::MoveRows {
        base: *base,
        indices: indices.map(|v| v.id),
        arrays: inner.arrays.iter().map(|v| v.id).collect(),
        start: inner.start,
        count: inner.count,
        hits,
        end,
    };
    Some(head)
}

#[cfg(not(target_os = "horizon"))]
#[derive(Default)]
pub struct BlockValues {
    pub live: std::collections::BTreeMap<Reg, usize>,
    pub(super) next: usize,
}

#[cfg(not(target_os = "horizon"))]
pub(super) fn row_run(body: &[Statement]) -> usize {
    let [Reg::Load(row), Reg::Imm(first), Reg::Cell(array, 0, 1), ..] = body[0].regs.as_slice()
    else {
        return 0;
    };
    if !(0..=i64::from(i32::MAX)).contains(first) {
        return 0;
    }
    let mut len = 0;
    for stmt in body.iter().take(8) {
        let [Reg::Load(r), Reg::Imm(col), Reg::Cell(v, 0, 1), ..] = stmt.regs.as_slice() else {
            break;
        };
        if r != row || v != array || *col != first + len as i64 {
            break;
        }
        len += 1;
        match &stmt.sink {
            Sink::Declare(dst) | Sink::Assign(dst, _) if dst != array && dst != row => {}
            _ => break,
        }
    }
    len
}

#[cfg(yu_aot)]
#[allow(clippy::too_many_arguments)]
pub(super) fn move_rows(
    vm: &mut Vm,
    st: &ExecState,
    limit: i64,
    base: u16,
    indices: [u16; 3],
    arrays: &[VarRef],
    start: usize,
    count: usize,
    hits: [u8; 3],
) -> Option<()> {
    let rows = usize::try_from(limit).ok()?;
    let last = usize::try_from(vm.store.scalar_int(at(base))?).ok()?;
    if st.loops.len() + 2 > NEST_LIMIT
        || !vm
            .store
            .move_rows_down(arrays, indices.map(at), last, rows, start, count)
    {
        return None;
    }
    let assignments = 2 + count * (arrays.len() + 1);
    for (opcode, n) in hits.into_iter().zip([assignments, 1, count + 1]) {
        vm.command_hits.add(opcode, (rows * n) as u64);
    }
    *vm.fused_commands.as_mut().expect("uncapped execution") += rows * (assignments + count + 2);
    Some(())
}

#[cfg(yu_aot)]
pub(super) fn reset_rows(
    vm: &mut Vm,
    st: &ExecState,
    ids: [u16; 4],
    limit: i64,
    cols: usize,
    hits: [u8; 3],
) -> Option<()> {
    let rows = usize::try_from(limit).ok()?;
    if st.loops.len() + 2 > NEST_LIMIT || !vm.store.clear_rows(ids, rows, cols) {
        return None;
    }
    let inner = 2 * cols as u64;
    for (opcode, count) in hits.into_iter().zip([inner + 2, 2, inner + 1]) {
        vm.command_hits.add(opcode, count * rows as u64);
    }
    *vm.fused_commands.as_mut().expect("uncapped execution") += 5 * rows;
    Some(())
}

#[cfg(yu_aot)]
pub(super) fn scan_counted_prefix(
    vm: &mut Vm,
    st: &mut ExecState,
    array: u16,
    op: u8,
    constant: Option<i64>,
    hits: [u8; 3],
    (id, opcode): (u16, u8),
) {
    if vm.store.scalar_int(at(id)).is_none() {
        return;
    }
    let skipped = scan_prefix(vm, st, array, op, constant, hits);
    if skipped > 0 {
        assert!(vm.store.write_skipped_counter(at(id), skipped));
        vm.command_hits.add(opcode, skipped as u64);
        *vm.fused_commands.as_mut().expect("uncapped execution") += skipped;
    }
}

#[cfg(yu_aot)]
#[inline(always)]
pub(super) fn scan_prefix(
    vm: &mut Vm,
    st: &mut ExecState,
    array: u16,
    op: u8,
    constant: Option<i64>,
    hits: [u8; 3],
) -> usize {
    let Some(slot) = vm.store.slot(at(array)) else {
        return 0;
    };
    let ([len], crate::value::SlotData::Int(values)) = (slot.dims.as_slice(), &slot.storage) else {
        return 0;
    };
    let Some(values) = values.get(..*len) else {
        return 0;
    };
    let skipped = scan_false_iterations(st, values, op, constant);
    if skipped != 0 {
        for opcode in hits {
            vm.command_hits.add(opcode, skipped as u64);
        }
        *vm.fused_commands.as_mut().expect("uncapped execution") += skipped * 3;
    }
    skipped
}

#[cfg(yu_aot)]
#[inline(always)]
pub fn scan_false_iterations(
    st: &mut ExecState,
    values: &[i64],
    op: u8,
    constant: Option<i64>,
) -> usize {
    let Some(top) = st.loops.last_mut() else {
        return 0;
    };
    let Ok(limit) = usize::try_from(top.limit) else {
        return 0;
    };
    if limit == 0 || limit >= values.len() || st.if_stack.len() >= NEST_LIMIT || top.counter != 1 {
        return 0;
    }
    let skipped = values[1..=limit]
        .iter()
        .position(|&value| {
            let (a, b) = match constant {
                Some(n) => (value, n),
                None => (values[0], value),
            };
            int_binary(op, a, b) != 0
        })
        .unwrap_or(limit);
    if skipped == limit {
        st.pc = top.end_pc + 1;
        st.base_a = st.if_stack.len() as u8;
        st.loops.pop();
    } else {
        top.counter += skipped as i64;
    }
    skipped
}

#[cfg(yu_aot)]
pub fn next_loop(st: &mut ExecState, next: u32) -> Option<()> {
    let top = st.loops.last_mut()?;
    let counter = top.counter.checked_add(1)?;
    if top.limit < 0 || counter <= top.limit {
        top.counter = counter;
        st.base_a = top.base_a;
        st.pc = top.body_pc;
    } else {
        st.loops.pop();
        st.pc = next;
    }
    Some(())
}
