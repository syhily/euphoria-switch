use yu_model::value::VarRef;
use yu_model::value::VarSpace;

#[cfg(yu_aot)]
use crate::vm::ExecState;
#[cfg(yu_aot)]
use crate::vm::Vm;
#[cfg(yu_aot)]
use crate::vm::handlers::NEST_LIMIT;
use crate::vm::plan::ExprOp;
use crate::vm::plan::ExprRef;
use crate::vm::plan::LoopFillValue;
use crate::vm::plan::Op;
use crate::vm::plan::Plan;
use crate::vm::plan::RowCopy;
use crate::vm::plan::ScriptBuilder;
use crate::vm::plan::aot::Reg;
use crate::vm::plan::aot::Sink;
use crate::vm::plan::aot::Statement;
use crate::vm::plan::aot::lower;
#[cfg(yu_aot)]
use crate::vm::plan::aot::runtime::at;
use crate::vm::plan::row_copy_plan;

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
        || flag.regs != [Reg::Load(counter), Reg::Imm(1), Reg::Binary(0x2d, 0, 1), Reg::Imm(0)]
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
        let (Some(ExprRef::Code { start, len: 3 }), ExprRef::Const(cols @ 1..)) = (p.row, p.limit) else {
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

pub(super) fn descending_rows(ops: &[Op], exprs: &[ExprOp], rows: &[RowCopy], pc: usize) -> Option<Statement> {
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
    let [
        Reg::Load(base),
        Reg::Counter,
        Reg::Binary(0x2d, 0, 1),
        Reg::Imm(1),
        Reg::Binary(0x2b, 2, 3),
    ] = src.regs.as_slice()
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
        || indices.iter().any(|v| v.space != VarSpace::At || v.id == *base)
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
        || body[4..body.len() - 2].iter().any(|op| op.opcode != hits[0])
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

pub(super) fn row_run(body: &[Statement]) -> usize {
    let [Reg::Load(row), Reg::Imm(first), Reg::Cell(array, 0, 1), ..] = body[0].regs.as_slice() else {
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
pub(super) struct MoveRowsChunk {
    pub start: usize,
    pub count: usize,
    pub hits: [u8; 3],
}

#[cfg(yu_aot)]
pub(super) fn move_rows(
    vm: &mut Vm,
    st: &ExecState,
    limit: i64,
    base: u16,
    indices: [u16; 3],
    arrays: &[VarRef],
    chunk: MoveRowsChunk,
) -> Option<()> {
    let MoveRowsChunk { start, count, hits } = chunk;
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

fn shift_reg_operand_indices(reg: Reg, base: usize) -> Reg {
    use crate::vm::plan::aot::Reg::Binary;
    use crate::vm::plan::aot::Reg::Cell;
    use crate::vm::plan::aot::Reg::Index;
    use crate::vm::plan::aot::Reg::Input;
    use crate::vm::plan::aot::Reg::NdIndex;
    use crate::vm::plan::aot::Reg::Negate;
    use crate::vm::plan::aot::Reg::StrArgEq;
    use crate::vm::plan::aot::Reg::StrArr2Lit;
    use crate::vm::plan::aot::Reg::StrArr2Var;
    use crate::vm::plan::aot::Reg::StrArrArr;
    use crate::vm::plan::aot::Reg::StrArrEq;
    use crate::vm::plan::aot::Reg::StrArrLit;
    use crate::vm::plan::aot::Reg::StrSysVar;
    use crate::vm::plan::aot::Reg::SysArr;

    match reg {
        Index(v, a) => Index(v, a + base),
        Cell(v, a, b) => Cell(v, a + base, b + base),
        Binary(op, a, b) => Binary(op, a + base, b + base),
        Negate(a) => Negate(a + base),
        StrArgEq(w, i, span, ne) => StrArgEq(w, i + base, span, ne),
        StrArrEq(arr, i, var, ne) => StrArrEq(arr, i + base, var, ne),
        StrArrLit(arr, i, span, ne) => StrArrLit(arr, i + base, span, ne),
        StrArr2Lit(arr, a, b, span, ne) => StrArr2Lit(arr, a + base, b + base, span, ne),
        StrArr2Var(arr, a, b, var, ne) => StrArr2Var(arr, a + base, b + base, var, ne),
        StrArrArr(l, a, r, b, ne) => StrArrArr(l, a + base, r, b + base, ne),
        StrSysVar(w, i, var, ne) => StrSysVar(w, i + base, var, ne),
        Input(i) => Input(i + base),
        NdIndex(v, idx) => NdIndex(v, idx.into_iter().map(|i| i + base).collect()),
        SysArr(v, idx) => SysArr(v, idx.into_iter().map(|i| i + base).collect()),
        other => other,
    }
}

pub(super) fn lower_loop_fill(op: Op, builder: &ScriptBuilder) -> Option<Statement> {
    let Plan::LoopFill(index) = op.plan else {
        return None;
    };
    let p = builder.loop_fills.get(index as usize)?;
    let is_str = matches!(p.value, LoopFillValue::Str(_));
    let space_ok = if is_str {
        p.var.space == VarSpace::Dollar
    } else {
        p.var.space == VarSpace::At
    };
    if !space_ok {
        return None;
    }
    let limit_stmt = lower(
        Op {
            plan: Plan::Loop {
                limit: p.limit,
                end_pc: 0,
            },
            opcode: op.opcode,
        },
        &builder.exprs,
    )?;
    let mut regs = limit_stmt.regs;
    let result = limit_stmt.result;
    let row_index = if let Some(row) = p.row {
        let row_stmt = lower(
            Op {
                plan: Plan::LetScalar {
                    var: p.var,
                    op: 0,
                    value: row,
                },
                opcode: op.opcode,
            },
            &builder.exprs,
        )?;
        let base = regs.len();
        for reg in row_stmt.regs {
            regs.push(shift_reg_operand_indices(reg, base));
        }
        Some(base + row_stmt.result)
    } else {
        None
    };
    Some(Statement {
        opcode: op.opcode,
        regs,
        result,
        sink: crate::vm::plan::aot::Sink::LoopFill {
            var: p.var.id,
            strings: is_str,
            lc_offset: p.lc_offset,
            value_int: match p.value {
                LoopFillValue::Int(v) => v,
                LoopFillValue::Str(_) => 0,
            },
            value_span: match p.value {
                LoopFillValue::Str(s) => s,
                LoopFillValue::Int(_) => 0,
            },
            row_index,
            let_opcode: p.let_opcode,
            loopend_opcode: p.loopend_opcode,
        },
    })
}

pub(super) fn lower_transfer_row(op: Op) -> Option<Statement> {
    let Plan::TransferRow {
        src,
        dst,
        src_row,
        dst_row,
        strings,
        count,
        assign,
        end,
    } = op.plan
    else {
        return None;
    };
    Some(Statement {
        opcode: op.opcode,
        regs: Vec::new(),
        result: 0,
        sink: crate::vm::plan::aot::Sink::TransferRow {
            src,
            dst,
            src_row,
            dst_row,
            strings,
            count,
            assign,
            end,
        },
    })
}
