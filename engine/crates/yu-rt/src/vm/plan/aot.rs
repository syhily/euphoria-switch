use super::*;
#[cfg(not(target_os = "horizon"))]
use std::fmt::Write;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Reg {
    Imm(i64),
    Load(u16),
    Index(u16, usize),
    Cell(u16, usize, usize),
    Counter,
    Param(bool, usize),
    Binary(u8, usize, usize),
    Negate(usize),
    StrArgEq(u8, usize, u16, bool),
    StrArrEq(u16, usize, u16, bool),
    StrArrLit(u16, usize, u16, bool),
    Input(usize),
    KeyCode(u16),
    SysInt(u16),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Sink {
    Declare(u16),
    Assign(u16, u8),
    Array(u16, u8, Vec<usize>),
    Shift(u16, bool, bool),
    StrParts {
        var: u16,
        start: u32,
        len: u8,
        declare: bool,
    },
    Cg {
        id_start: u32,
        id_len: u16,
        idno_start: u32,
        idno_len: u16,
        args_start: u32,
        args_len: u8,
        file_slot: u8,
    },
    CgAct(u32),
    VarInfo(u32),
    Branch(u32, u32, u8),
    Else(u32),
    EndIf,
    Blend,
    Loop(u32),
    MoveRows {
        base: u16,
        indices: [u16; 3],
        arrays: Vec<u16>,
        start: usize,
        count: i32,
        hits: [u8; 3],
        end: u32,
    },
    ClearRows {
        ids: [u16; 4],
        cols: i32,
        hits: [u8; 3],
    },
    Scan {
        end: u32,
        counter: Option<(u16, u8)>,
        array: u16,
        op: u8,
        constant: Option<i64>,
        hits: [u8; 3],
    },
    EndLoop,
    Barrier,
    Call(u32),
    Return(u32, u8),
}

#[derive(Debug, PartialEq, Eq)]
struct Statement {
    opcode: u8,
    regs: Vec<Reg>,
    result: usize,
    sink: Sink,
}

fn lower(op: Op, exprs: &[ExprOp]) -> Option<Statement> {
    let control = match op.plan {
        Plan::IfEnd => Some(Sink::EndIf),
        Plan::IfBlend => Some(Sink::Blend),
        Plan::LoopEnd => Some(Sink::EndLoop),
        Plan::Gosub(i) => Some(Sink::Call(i)),
        Plan::Return {
            rets_start,
            rets_len,
        } => Some(Sink::Return(rets_start, rets_len)),
        _ => None,
    };
    if let Some(sink) = control {
        return Some(Statement {
            opcode: op.opcode,
            regs: Vec::new(),
            result: 0,
            sink,
        });
    }
    if let Plan::Cg {
        id_start,
        id_len,
        idno_start,
        idno_len,
        args_start,
        args_len,
        file_slot,
    } = op.plan
    {
        return Some(Statement {
            opcode: op.opcode,
            regs: Vec::new(),
            result: 0,
            sink: Sink::Cg {
                id_start,
                id_len,
                idno_start,
                idno_len,
                args_start,
                args_len,
                file_slot,
            },
        });
    }
    if let Plan::CgAct(index) = op.plan {
        return Some(Statement {
            opcode: op.opcode,
            regs: Vec::new(),
            result: 0,
            sink: Sink::CgAct(index),
        });
    }
    if let Plan::VarInfo(index) = op.plan {
        return Some(Statement {
            opcode: op.opcode,
            regs: Vec::new(),
            result: 0,
            sink: Sink::VarInfo(index),
        });
    }
    let string = match op.plan {
        Plan::LetStrParts { var, start, len } if var.space == VarSpace::Dollar => {
            Some((var.id, start, len, false))
        }
        Plan::DeclareStrParts { var, start, len } if var.space == VarSpace::Dollar => {
            Some((var.id, start, len, true))
        }
        _ => None,
    };
    if let Some((var, start, len, declare)) = string {
        return Some(Statement {
            opcode: op.opcode,
            regs: Vec::new(),
            result: 0,
            sink: Sink::StrParts {
                var,
                start,
                len,
                declare,
            },
        });
    }
    let mut single = [ExprOp::LoadLc];
    let (code, mut sink, dims) = match op.plan {
        Plan::LetArray {
            var,
            op,
            dims,
            code_start,
            code_len,
        } if var.space == VarSpace::At => {
            let start = code_start as usize;
            (
                exprs.get(start..start + code_len as usize)?,
                Sink::Array(var.id, op, vec![]),
                dims as usize,
            )
        }
        plan => {
            let (expr, sink) = match plan {
                Plan::Shift { var, pos, push } => (
                    ExprRef::Var(VarRef::new(VarSpace::At, pos)),
                    Sink::Shift(var.id, var.space == VarSpace::Dollar, push),
                ),
                Plan::DeclareInt { var, init } if var.space == VarSpace::At => {
                    (init, Sink::Declare(var.id))
                }
                Plan::LetScalar { var, op, value } if var.space == VarSpace::At => {
                    (value, Sink::Assign(var.id, op))
                }
                Plan::If {
                    cond,
                    else_pc,
                    end_pc,
                    fused_end_opcode,
                } if end_pc != 0 => (cond, Sink::Branch(else_pc, end_pc, fused_end_opcode)),
                Plan::ElseCond { cond, next_pc } => (cond, Sink::Else(next_pc)),
                Plan::Loop { limit, end_pc } => (limit, Sink::Loop(end_pc)),
                _ => return None,
            };
            let code = match expr {
                ExprRef::Const(n) => {
                    single[0] = ExprOp::ConstI32(n);
                    &single[..]
                }
                ExprRef::Var(v) => {
                    single[0] = ExprOp::LoadVar(v);
                    &single[..]
                }
                ExprRef::Code { start, len } => {
                    exprs.get(start as usize..start as usize + len as usize)?
                }
                ExprRef::Direct(_) => return None,
            };
            (code, sink, 0)
        }
    };
    if code.len() > 32 {
        return None;
    }
    let mut regs = Vec::new();
    let mut stack = Vec::new();
    for &ins in code {
        use ExprOp::*;
        let reg = match ins {
            ConstI32(n) => Reg::Imm(i64::from(n)),
            LoadVar(v) if v.space == VarSpace::At => Reg::Load(v.id),
            LoadArr1(v) if v.space == VarSpace::At => Reg::Index(v.id, stack.pop()?),
            LoadArr2(v) if v.space == VarSpace::At => {
                let j = stack.pop()?;
                Reg::Cell(v.id, stack.pop()?, j)
            }
            LoadLc => Reg::Counter,
            StrSysEqLit { which, span, ne } => Reg::StrArgEq(which, stack.pop()?, span, ne),
            StrArr1EqVar { arr, var, ne } => Reg::StrArrEq(arr, stack.pop()?, var, ne),
            StrArr1EqLit { var, span, ne } => Reg::StrArrLit(var, stack.pop()?, span, ne),
            LoadInp => Reg::Input(stack.pop()?),
            LoadKeyCode(code) => Reg::KeyCode(code),
            LoadSys(id) => Reg::SysInt(id),
            LoadPint | LoadRint => {
                let Reg::Imm(n @ 1..=16) = regs[stack.pop()?] else {
                    return None;
                };
                Reg::Param(matches!(ins, LoadRint), n as usize - 1)
            }
            Bin(op) => {
                let rhs = stack.pop()?;
                let lhs = stack.pop()?;
                match (&regs[lhs], &regs[rhs]) {
                    (Reg::Imm(a), Reg::Imm(b)) => Reg::Imm(int_binary(op, *a, *b)),
                    _ => Reg::Binary(op, lhs, rhs),
                }
            }
            Neg => {
                let value = stack.pop()?;
                match &regs[value] {
                    Reg::Imm(n) => Reg::Imm(n.wrapping_neg()),
                    _ => Reg::Negate(value),
                }
            }
            _ => return None,
        };
        let index = regs.iter().position(|r| *r == reg).unwrap_or_else(|| {
            regs.push(reg);
            regs.len() - 1
        });
        stack.push(index);
    }
    let result = stack.pop()?;
    if stack.len() != dims {
        return None;
    }
    if let Sink::Array(_, _, indices) = &mut sink {
        *indices = stack;
    }
    Some(Statement {
        opcode: op.opcode,
        regs,
        result,
        sink,
    })
}

fn structured_loop(ops: &[Op], exprs: &[ExprOp], pc: usize) -> Option<Vec<Statement>> {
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
                if loops.last().is_some_and(|&(loop_end, if_depth)| {
                    loop_end == here && closes.len() == if_depth
                }) =>
            {
                loops.pop();
            }
            _ if here == end => return None,
            Sink::Branch(0, target, opcode)
                if opcode != 0 && (target as usize) > here && (target as usize) < bound =>
            {
                closes.push(target as usize)
            }
            Sink::Branch(_, target, _) if (target as usize) > here && (target as usize) < bound => {
                closes.push(target as usize);
            }
            Sink::EndIf if closes.pop() == Some(here) => {}
            Sink::Declare(..)
            | Sink::Assign(..)
            | Sink::Array(..)
            | Sink::Shift(..)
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

fn loop_segments(body: &[Statement]) -> Vec<(usize, usize)> {
    let mut segments = Vec::new();
    let mut start = None;
    for (i, stmt) in body.iter().enumerate().skip(1) {
        if stmt.sink == Sink::Barrier {
            if let Some(start) = start.take() {
                segments.push((start, i));
            }
            continue;
        }
        if stmt.sink == Sink::EndLoop && start.is_some_and(|start| start != i) {
            segments.push((start.take().unwrap(), i));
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

fn loop_frames(pc: usize, body: &[Statement]) -> Vec<Option<(u32, u32)>> {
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

fn guarded_scan(ops: &[Op], exprs: &[ExprOp], pc: usize) -> Option<Statement> {
    let Plan::Loop { end_pc: end, .. } = ops.get(pc)?.plan else {
        return None;
    };
    let tail = end as usize;
    if tail < pc + 4
        || !matches!(ops.get(tail)?.plan, Plan::LoopEnd)
        || !matches!(ops[tail - 1].plan, Plan::IfEnd)
    {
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
        [Reg::Imm(0), Reg::Index(a, 0), Reg::Counter, Reg::Index(b, 2), Reg::Binary(op, 1, 3)]
            if a == b =>
        {
            (*a, *op, None)
        }
        _ => return None,
    };
    if !matches!(op, 0x21 | 0x3c | 0x3d | 0x3e | 0x53 | 0x5a)
        || guard.result + 1 != guard.regs.len()
    {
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

fn clear_rows(ops: &[Op], builder: &ScriptBuilder, pc: usize) -> Option<Statement> {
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

fn descending_rows(ops: &[Op], exprs: &[ExprOp], rows: &[RowCopy], pc: usize) -> Option<Statement> {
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

fn local_return_sites(
    id: u32,
    ops: &[Op],
    builder: &ScriptBuilder,
) -> std::collections::BTreeSet<usize> {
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

fn if_control_ends(ops: &[Op]) -> std::collections::BTreeMap<usize, usize> {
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

fn native_block(
    ops: &[Op],
    builder: &ScriptBuilder,
    rows: &[RowCopy],
    pc: usize,
) -> Vec<Statement> {
    if let Some(head) = descending_rows(ops, &builder.exprs, rows, pc) {
        return vec![head];
    }
    if let Some(head) = clear_rows(ops, builder, pc) {
        return vec![head];
    }
    block(ops, &builder.exprs, pc)
}

fn block(ops: &[Op], exprs: &[ExprOp], pc: usize) -> Vec<Statement> {
    if let Some(head) = guarded_scan(ops, exprs, pc) {
        return vec![head];
    }
    if let Some(body) = structured_loop(ops, exprs, pc) {
        return body;
    }
    let mut out = Vec::new();
    for &op in ops.iter().skip(pc).take(12) {
        if !out.is_empty() && matches!(op.plan, Plan::Loop { .. }) {
            break;
        }
        let Some(stmt) = lower(op, exprs) else { break };
        let end = !matches!(
            stmt.sink,
            Sink::Declare(..)
                | Sink::Assign(..)
                | Sink::Array(..)
                | Sink::Shift(..)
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

impl Vm {
    #[cfg(not(target_os = "horizon"))]
    pub fn generate_aot(
        mut self,
        counts: &std::collections::BTreeMap<(u32, usize), u64>,
    ) -> Result<(String, Vec<u8>), Diag> {
        let ids: Vec<_> = self.tables.script_paths.keys().copied().collect();
        let mut data = Vec::new();
        let mut index = String::new();
        let abi = archive::abi(&self);
        let mut selected = Vec::new();
        let mut control_ends = std::collections::BTreeMap::new();
        let mut return_sites = std::collections::BTreeMap::new();
        let mut call_targets = std::collections::BTreeMap::new();
        let mut total = 0;
        let mut eligible = 0;
        let mut missing = 0;
        for &id in &ids {
            let path = format!("ysbin/yst{id:05}.ybn");
            if !self.src.exists(&yu_vfs::LookupKey::new(
                path.as_bytes(),
                yu_vfs::Codec::Cp932,
            )?) {
                missing += 1;
                continue;
            }
            self.tables.load_script(self.src.as_ref(), id)?;
            let (ops, mut builder) = self.lower_script(id);
            let sites = local_return_sites(id, &ops, &builder);
            for (pc, op) in ops.iter().enumerate() {
                let Plan::Gosub(index) = op.plan else {
                    continue;
                };
                if let Some(call) = builder.calls.get(index as usize) {
                    call_targets.insert((id, pc), call.target);
                }
            }
            if !sites.is_empty() {
                return_sites.insert(id, sites);
            }
            control_ends.extend(
                if_control_ends(&ops)
                    .into_iter()
                    .map(|(pc, end)| ((id, pc), end)),
            );
            let script = self.tables.script(id).expect("loaded script");
            for window in &script.windows {
                builder
                    .windows
                    .push(script.window_payload(window).unwrap_or_default());
            }
            let encoded = archive::encode(&ops, &builder);
            let restored = archive::decode(&encoded, ops.len()).expect("valid generated IR");
            assert_eq!(
                archive::encode(&restored.0, &restored.1),
                encoded,
                "script {id} failed IR round trip"
            );
            let fingerprint = archive::fingerprint(self.tables.script(id).expect("loaded script"));
            let start = data.len();
            data.extend_from_slice(&encoded);
            let digest = crate::sysvar_abi::sha256_hex(&encoded);
            writeln!(
                index,
                "{id} => Some(({start}..{}, {fingerprint:?}, {digest:?})),",
                data.len()
            )
            .unwrap();
            total += ops.len();
            let mut covered_until = 0;
            let mut resume_sites = std::collections::BTreeSet::new();
            for pc in 0..ops.len() {
                let mut hits = counts.get(&(id, pc)).copied().unwrap_or(0);
                if let Plan::Loop { end_pc, .. } = ops[pc].plan {
                    hits = hits.max(counts.get(&(id, end_pc as usize)).copied().unwrap_or(0));
                }
                let cgact_op = matches!(ops[pc].plan, Plan::CgAct(_));
                if pc < covered_until
                    && ((hits < 10000 && !(cgact_op && hits >= 100)) || resume_sites.contains(&pc))
                {
                    continue;
                }
                let body = native_block(&ops, &builder, &[], pc);
                if body.is_empty() {
                    continue;
                }
                let end = pc + body.len();
                eligible += end.saturating_sub(covered_until.max(pc));
                covered_until = covered_until.max(end);
                let cgact = cgact_op;
                if hits >= 2000 || (cgact && hits >= 100) {
                    let shifts = body
                        .iter()
                        .filter(|s| matches!(s.sink, Sink::Shift(..)))
                        .count();
                    let score = hits
                        .saturating_mul(shifts.max(1) as u64)
                        .saturating_mul(if cgact { 32 } else { 1 });
                    if is_fragmented_loop(&body) {
                        resume_sites.insert(pc);
                        resume_sites.extend(
                            loop_segments(&body)
                                .into_iter()
                                .map(|(start, _)| pc + start),
                        );
                    }
                    selected.push((score, id, pc, body));
                }
            }
            self.tables.scripts[id as usize] = None;
        }
        selected.sort_by_key(|(score, id, pc, _)| (std::cmp::Reverse(*score), *id, *pc));
        let candidates = selected.len();
        let mut primary = Vec::new();
        let mut cgact = Vec::new();
        for row in selected {
            if matches!(row.3.first().map(|s| &s.sink), Some(Sink::CgAct(_))) {
                cgact.push(row);
            } else {
                primary.push(row);
            }
        }
        primary.truncate(1280);
        cgact.truncate(32);
        selected = primary;
        selected.extend(cgact);
        if selected.is_empty() {
            return Err(diag::fatal(
                code::rt::SCRIPT_ERROR,
                Boundary::Script,
                "no eligible AOT blocks",
            ));
        }
        selected.sort_by_key(|(_, id, pc, _)| (*id, *pc));
        eprintln!(
            "yu-aot: scripts={} missing={missing} commands={total} native_ir={eligible} candidates={candidates} native_blocks={}",
            ids.len(),
            selected.len()
        );
        let loops = selected
            .iter()
            .filter(|(_, _, _, body)| is_loop(body))
            .count();
        eprintln!("yu-aot: native_loops={loops}");
        let mut code = String::new();
        code.push_str("static RUNTIME: &[Option<Runtime>] = &[\n");
        for kind in &self.handler_of {
            let kind = match kind {
                HandlerKind::Unknown => {
                    code.push_str("None,\n");
                    continue;
                }
                HandlerKind::Domain(domain) => format!("Domain(Domain::{domain:?})"),
                other => format!("{other:?}"),
            };
            writeln!(
                code,
                "Some(|vm,st,task,cmd| vm.invoke_handler(HandlerKind::{kind},st,task,cmd,None)),"
            )
            .unwrap();
        }
        code.push_str("];\n");
        for (_, id, pc, body) in &selected {
            emit(&mut code, *id, *pc, body);
        }
        let links = emit_links(
            &mut code,
            &selected,
            &control_ends,
            &return_sites,
            &call_targets,
        );
        eprintln!("yu-aot: linked_entries={}", links.len());
        code.push_str("fn entries(id:u32)-> &'static [Entry<'static>] {match id {\n");
        for id in selected
            .iter()
            .map(|row| row.1)
            .collect::<std::collections::BTreeSet<_>>()
        {
            writeln!(code, "{id}=>&[").unwrap();
            for (_, _, pc, body) in selected.iter().filter(|(_, sid, _, _)| *sid == id) {
                let link = match links.get(&(id, *pc)) {
                    Some(targets) => format!("Some((link_{id}_{pc}, &{targets:?}))"),
                    None => "None".to_owned(),
                };
                writeln!(
                    code,
                    "({pc}, {:?}, block_{id}_{pc}, {link}),",
                    format!("{body:?}")
                )
                .unwrap();
            }
            code.push_str("],\n");
        }
        code.push_str("_=>&[]}}\n");
        writeln!(code, "const ABI: &str = {abi:?};").unwrap();
        writeln!(code, "fn archive_slot(id:u32) -> Option<(std::ops::Range<usize>, &'static str, &'static str)> {{ match id {{ {index} _ => None }} }}").unwrap();
        eprintln!(
            "yu-aot: archived_scripts={} IR_bytes={}",
            ids.len() - missing,
            data.len()
        );
        Ok((code, data))
    }
}

#[cfg(not(target_os = "horizon"))]
fn emit_links(
    code: &mut String,
    selected: &[(u64, u32, usize, Vec<Statement>)],
    control_ends: &std::collections::BTreeMap<(u32, usize), usize>,
    return_sites: &std::collections::BTreeMap<u32, std::collections::BTreeSet<usize>>,
    call_targets: &std::collections::BTreeMap<(u32, usize), LabelTarget>,
) -> std::collections::BTreeMap<(u32, usize), Vec<usize>> {
    use std::collections::BTreeMap;
    const MAX_DEPTH: usize = 8;
    const MIN_LINK_SCORE: u64 = 20_000;
    let entry_ops: BTreeMap<_, _> = selected
        .iter()
        .map(|(_, id, pc, body)| ((*id, *pc), body[0].opcode))
        .collect();
    let mut depths = BTreeMap::new();
    let mut links = BTreeMap::new();
    for (score, id, pc, body) in selected.iter().rev() {
        if *score < MIN_LINK_SCORE {
            continue;
        }
        let next = pc + body.len();
        let is_return = matches!(body.last().unwrap().sink, Sink::Return(..));
        let is_call = matches!(body.last().unwrap().sink, Sink::Call(..));
        let mut targets = vec![next];
        match body.last().unwrap().sink {
            Sink::Branch(alt, end, fused) => {
                let otherwise = if alt != 0 {
                    alt
                } else {
                    end.saturating_add(u32::from(fused != 0))
                };
                targets.push(otherwise as usize);
            }
            Sink::Else(alt) => targets.push(if alt != 0 {
                alt as usize
            } else {
                control_ends
                    .get(&(*id, pc + body.len() - 1))
                    .copied()
                    .unwrap_or(0)
            }),
            Sink::Blend => {
                targets.clear();
                if let Some(&end) = control_ends.get(&(*id, pc + body.len() - 1)) {
                    targets.push(end);
                }
            }
            Sink::Call(..) => {
                targets.clear();
                if let Some(target) = call_targets.get(&(*id, *pc)) {
                    if target.script_id == *id {
                        targets.push(target.pc as usize);
                    }
                }
            }
            Sink::Return(..) => {
                targets.clear();
                if let Some(sites) = return_sites.get(id) {
                    targets.extend(sites.iter().copied());
                }
            }
            Sink::Declare(..)
            | Sink::Assign(..)
            | Sink::Array(..)
            | Sink::Shift(..)
            | Sink::StrParts { .. }
            | Sink::Cg { .. }
            | Sink::CgAct(_)
            | Sink::VarInfo(_)
            | Sink::EndIf => {}
            _ => targets.clear(),
        }
        targets.dedup();
        targets.retain(|&to| {
            if is_return || is_call {
                entry_ops.contains_key(&(*id, to))
            } else {
                depths
                    .get(&(*id, to))
                    .is_some_and(|&(depth, _)| depth < MAX_DEPTH)
            }
        });
        let depth = targets
            .iter()
            .map(|&to| depths.get(&(*id, to)).map_or(0, |entry| entry.0))
            .max()
            .unwrap_or(0)
            + 1;
        let opcode = body[0].opcode;
        depths.insert((*id, *pc), (depth, opcode));
        if targets.is_empty() {
            continue;
        }
        writeln!(
            code,
            "fn link_{id}_{pc}(vm:&mut Vm,st:&mut ExecState,c:&mut Chain)->Flow {{"
        )
        .unwrap();
        writeln!(code, "match c.step(vm,st,{id},{pc},{opcode},block_{id}_{pc}) {{Flow::Next if st.script_id=={id}=>{{}}, other=>return other}} match st.pc {{").unwrap();
        for &to in &targets {
            let (depth, op) = if is_return || is_call {
                (
                    depths.get(&(*id, to)).map_or(0, |entry| entry.0),
                    entry_ops[&(*id, to)],
                )
            } else {
                depths[&(*id, to)]
            };
            if depth > 1 && !is_call {
                writeln!(code, "{to}=>link_{id}_{to}(vm,st,c),").unwrap();
            } else {
                writeln!(code, "{to}=>c.step(vm,st,{id},{to},{op},block_{id}_{to}),").unwrap();
            }
        }
        code.push_str("_=>Flow::Next}}\n");
        links.insert((*id, *pc), targets);
    }
    links
}

fn is_loop(body: &[Statement]) -> bool {
    matches!(body.first().map(|s| &s.sink), Some(Sink::Loop(_)))
        && matches!(body.last().map(|s| &s.sink), Some(Sink::EndLoop))
}

fn is_fragmented_loop(body: &[Statement]) -> bool {
    is_loop(body)
        && (body.iter().any(|stmt| {
            matches!(
                stmt.sink,
                Sink::Barrier
                    | Sink::Else(..)
                    | Sink::Blend
                    | Sink::Call(..)
                    | Sink::Return(..)
                    | Sink::Branch(_, _, 0)
            ) || matches!(stmt.sink, Sink::Branch(alt, _, _) if alt != 0)
        }) || body
            .iter()
            .skip(1)
            .any(|stmt| matches!(stmt.sink, Sink::Loop(..))))
}

#[cfg(not(target_os = "horizon"))]
#[derive(Default)]
struct BlockValues {
    live: std::collections::BTreeMap<Reg, usize>,
    next: usize,
}

#[cfg(not(target_os = "horizon"))]
impl BlockValues {
    fn operand(reg: &Reg, ids: &[usize]) -> Reg {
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

    fn commit(&mut self, sink: &Sink, ids: &[usize], result: usize) {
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

#[cfg(not(target_os = "horizon"))]
fn row_run(body: &[Statement]) -> usize {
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

#[cfg(not(target_os = "horizon"))]
fn emit(out: &mut String, id: u32, pc: usize, body: &[Statement]) {
    if is_fragmented_loop(body) {
        emit_fragmented_loop(out, id, pc, body);
        return;
    }
    writeln!(
        out,
        "#[allow(unused_variables)] fn block_{id}_{pc}(vm:&mut Vm,st:&mut ExecState)->Option<()> {{"
    )
    .unwrap();
    let loop_body = is_loop(body);
    let mut values = BlockValues::default();
    let mut window = 0..0;
    for (i, stmt) in body.iter().enumerate() {
        let here = pc + i;
        if loop_body && matches!(stmt.sink, Sink::EndLoop) {
            out.push_str("}\n");
        }
        let mut ids = Vec::with_capacity(stmt.regs.len());
        for local in &stmt.regs {
            let reg = BlockValues::operand(local, &ids);
            if let Some(&id) = values.live.get(&reg) {
                ids.push(id);
                continue;
            }
            let r = values.next;
            values.next += 1;
            ids.push(r);
            let rhs = match &reg {
                Reg::Imm(n) => format!("{n}i64"),
                Reg::Load(v) => format!("vm.store.scalar_int(at({v}))?"),
                Reg::Index(v, a) => format!("vm.store.array_int_1d(at({v}),r{a})?"),
                Reg::Cell(v, a, b) => {
                    if ids.len() == 3 && !window.contains(&i) {
                        let len = row_run(&body[i..]);
                        if len > 1 {
                            window = i..i + len;
                            writeln!(out, "let row{i}=vm.store.int_row_window::<{len}>(at({v}),r{a},r{b} as usize);").unwrap();
                        }
                    }
                    if ids.len() == 3 && window.contains(&i) {
                        format!(
                            "match row{} {{ Some(ref cells)=>cells[{}], None=>vm.store.array_int_2d(at({v}),r{a},r{b})? }}",
                            window.start,
                            i - window.start
                        )
                    } else {
                        format!("vm.store.array_int_2d(at({v}),r{a},r{b})?")
                    }
                }
                Reg::StrArgEq(which, i, span, ne) => format!(
                    "i64::from((vm.str_sys_slice(st,{which},r{i})?==vm.compiled[{id}].as_ref()?.str_bytes({span}))^{ne})"
                ),
                Reg::StrArrEq(arr, i, var, ne) => format!(
                    "i64::from((vm.store.array_str_1d(VarRef::new(VarSpace::Dollar,{arr}),r{i})?==vm.store.scalar_str(VarRef::new(VarSpace::Dollar,{var}))?)^{ne})"
                ),
                Reg::StrArrLit(arr, i, span, ne) => format!(
                    "i64::from((vm.store.array_str_1d(VarRef::new(VarSpace::Dollar,{arr}),r{i})?==vm.compiled[{id}].as_ref()?.str_bytes({span}))^{ne})"
                ),
                Reg::Input(i) => format!("vm.input.inp(r{i}).ok()?"),
                Reg::KeyCode(code) => format!("vm.input.counter_code({code}i64)"),
                Reg::SysInt(sys) => format!(
                    "{{if vm.other.is_some(){{return None;}}crate::sysvar::read(vm,st,VarRef::new(VarSpace::At,{sys}),&[]).ok()?.as_int()?}}"
                ),
                Reg::Counter => "st.loops.last().map_or(0,|l|l.counter)".into(),
                Reg::Param(ret, slot) => format!(
                    "match &st.frames.last()?.{}[{slot}] {{None=>0,Some(Value::Int(v))=>*v,_=>return None}}",
                    if *ret { "ret" } else { "args" }
                ),
                Reg::Binary(op, a, b) => format!("int_binary({op},r{a},r{b})"),
                Reg::Negate(a) => format!("r{a}.wrapping_neg()"),
            };
            writeln!(out, "let r{r}:i64={rhs};").unwrap();
            values.live.insert(reg, r);
        }
        let val = ids.get(stmt.result).copied().unwrap_or_default();
        match &stmt.sink {
            Sink::Declare(v) => writeln!(out, "vm.store.reset_scalar_int(at({v}),r{val});"),
            Sink::Assign(v, op) => writeln!(
                out,
                "if !vm.store.write_scalar_int_op(at({v}),{op},r{val}) {{return None;}}"
            ),
            Sink::Shift(v, string, push) => {
                let space = if *string { "Dollar" } else { "At" };
                writeln!(out, "vm.store.shift_1d(VarRef::new(VarSpace::{space},{v}),r{val}.max(0) as usize,{push}).ok()?;vm.varact_calls=vm.varact_calls.saturating_add(1);")
            }
            Sink::Array(v, op, indices) => {
                let args = indices.iter().map(|&i| format!("r{}", ids[i])).collect::<Vec<_>>().join(",");
                writeln!(
                    out,
                    "if !vm.store.write_array_int_op(at({v}),&[{args}],{op},r{val}) {{return None;}}"
                )
            }
            Sink::StrParts { var, start, len, declare } => writeln!(
                out,
                "str_parts(vm,st,{id},{var},{start},{len},{declare})?;"
            ),
            Sink::Cg { id_start, id_len, idno_start, idno_len, args_start, args_len, file_slot } => writeln!(
                out,
                "cg(vm,st,{id},{here},{id_start},{id_len},{idno_start},{idno_len},{args_start},{args_len},{file_slot})?;"
            ),
            Sink::CgAct(index) => writeln!(out, "cgact(vm,st,{id},{here},{index})?;"),
            Sink::VarInfo(index) => writeln!(out, "varinfo(vm,st,{id},{here},{index})?;"),
            Sink::Branch(alt, end, opcode) => writeln!(out, "branch(vm,st,{here},{alt},{end},{opcode},r{val})?;"),
            Sink::Else(next) => writeln!(
                out,
                "let end=st.if_stack.last()?.end_pc;st.pc=if r{val}!=0 {{{}}} else if {next}!=0 {{{next}}}else{{end}};",
                here + 1
            ),
            Sink::EndIf => writeln!(out, "st.if_stack.pop()?;st.base_a=st.if_stack.len() as u8;"),
            Sink::Blend => writeln!(out, "st.pc=st.if_stack.last()?.end_pc;"),
            Sink::Loop(end) => writeln!(out, "start_loop(st,{here},{end},r{val})?;"),
            Sink::MoveRows {base,indices,arrays,start,count,hits,end} => writeln!(out,
                "move_rows(vm,st,r{val},{base},{indices:?},&{arrays:?}.map(at),{start},{count},{hits:?})?;st.pc={};", end+1),
            Sink::ClearRows { ids, cols, hits } => writeln!(
                out,
                "reset_rows(vm,st,{ids:?},r{val},{cols},{hits:?})?;st.pc={};",
                here + 10
            ),
            Sink::Scan {
                end,
                counter,
                array,
                op,
                constant,
                hits,
            } => {
                writeln!(out, "start_loop(st,{here},{end},r{val})?;").unwrap();
                if let Some((var, opcode)) = counter {
                    writeln!(out, "scan_counted_prefix(vm,st,{array},{op},{constant:?},{hits:?},({var},{opcode}));")
                } else {
                    writeln!(out, "scan_prefix(vm,st,{array},{op},{constant:?},{hits:?});")
                }
            },
            Sink::EndLoop => writeln!(out, "next_loop(st,{})?;", here + 1),
            Sink::Barrier => unreachable!(),
            Sink::Call(index) => writeln!(out, "call(vm,st,{id},{here},{index})?;"),
            Sink::Return(start, len) => writeln!(out, "ret(vm,st,{id},{start},{len})?;"),
        }
        .unwrap();
        if matches!(
            stmt.sink,
            Sink::Declare(..)
                | Sink::Assign(..)
                | Sink::Array(..)
                | Sink::Shift(..)
                | Sink::StrParts { .. }
                | Sink::Cg { .. }
                | Sink::CgAct(_)
                | Sink::VarInfo(_)
                | Sink::EndIf
        ) {
            writeln!(out, "st.pc={};", here + 1).unwrap();
        }
        if i > 0 {
            writeln!(out, "hit(vm,{});", stmt.opcode).unwrap();
        }
        values.commit(&stmt.sink, &ids, stmt.result);
        match stmt.sink {
            Sink::Loop(end) if loop_body => {
                writeln!(
                    out,
                    "if r{val}<0 {{return Some(());}} loop {{ if st.pc != {end} {{"
                )
                .unwrap();
            }
            Sink::Branch(..) if loop_body => {
                writeln!(out, "if st.pc=={} {{", here + 1).unwrap();
            }
            Sink::EndIf if loop_body => {
                out.push_str("}\n");
            }
            Sink::EndLoop if loop_body => {
                writeln!(out, "if st.pc != {} {{break;}} }}", pc + 1).unwrap();
            }
            _ => {}
        }
    }
    out.push_str("Some(())}\n");
}

#[cfg(not(target_os = "horizon"))]
fn emit_fragmented_statement(
    out: &mut String,
    id: u32,
    here: usize,
    stmt: &Statement,
    values: &mut BlockValues,
) -> usize {
    let mut ids = Vec::with_capacity(stmt.regs.len());
    for local in &stmt.regs {
        let reg = BlockValues::operand(local, &ids);
        if let Some(&id) = values.live.get(&reg) {
            ids.push(id);
            continue;
        }
        let r = values.next;
        values.next += 1;
        ids.push(r);
        let rhs = match &reg {
            Reg::Imm(n) => format!("{n}i64"),
            Reg::Load(v) => format!("vm.store.scalar_int(at({v}))?"),
            Reg::Index(v, a) => format!("vm.store.array_int_1d(at({v}),r{a})?"),
            Reg::Cell(v, a, b) => format!("vm.store.array_int_2d(at({v}),r{a},r{b})?"),
            Reg::StrArgEq(which, i, span, ne) => format!(
                "i64::from((vm.str_sys_slice(st,{which},r{i})?==vm.compiled[{id}].as_ref()?.str_bytes({span}))^{ne})"
            ),
            Reg::StrArrEq(arr, i, var, ne) => format!(
                "i64::from((vm.store.array_str_1d(VarRef::new(VarSpace::Dollar,{arr}),r{i})?==vm.store.scalar_str(VarRef::new(VarSpace::Dollar,{var}))?)^{ne})"
            ),
            Reg::StrArrLit(arr, i, span, ne) => format!(
                "i64::from((vm.store.array_str_1d(VarRef::new(VarSpace::Dollar,{arr}),r{i})?==vm.compiled[{id}].as_ref()?.str_bytes({span}))^{ne})"
            ),
            Reg::Input(i) => format!("vm.input.inp(r{i}).ok()?"),
            Reg::KeyCode(code) => format!("vm.input.counter_code({code}i64)"),
            Reg::SysInt(sys) => format!(
                "{{if vm.other.is_some(){{return None;}}crate::sysvar::read(vm,st,VarRef::new(VarSpace::At,{sys}),&[]).ok()?.as_int()?}}"
            ),
            Reg::Counter => "st.loops.last().map_or(0,|l|l.counter)".into(),
            Reg::Param(ret, slot) => format!(
                "match &st.frames.last()?.{}[{slot}] {{None=>0,Some(Value::Int(v))=>*v,_=>return None}}",
                if *ret { "ret" } else { "args" }
            ),
            Reg::Binary(op, a, b) => format!("int_binary({op},r{a},r{b})"),
            Reg::Negate(a) => format!("r{a}.wrapping_neg()"),
        };
        writeln!(out, "let r{r}:i64={rhs};").unwrap();
        values.live.insert(reg, r);
    }
    let val = ids.get(stmt.result).copied().unwrap_or_default();
    match &stmt.sink {
        Sink::Declare(v) => writeln!(out, "vm.store.reset_scalar_int(at({v}),r{val});"),
        Sink::Assign(v, op) => writeln!(
            out,
            "if !vm.store.write_scalar_int_op(at({v}),{op},r{val}) {{return None;}}"
        ),
        Sink::Array(v, op, indices) => {
            let args = indices
                .iter()
                .map(|&i| format!("r{}", ids[i]))
                .collect::<Vec<_>>()
                .join(",");
            writeln!(
                out,
                "if !vm.store.write_array_int_op(at({v}),&[{args}],{op},r{val}) {{return None;}}"
            )
        }
        Sink::StrParts { var, start, len, declare } => writeln!(
            out,
            "str_parts(vm,st,{id},{var},{start},{len},{declare})?;"
        ),
        Sink::Cg { id_start, id_len, idno_start, idno_len, args_start, args_len, file_slot } => writeln!(
            out,
            "cg(vm,st,{id},{here},{id_start},{id_len},{idno_start},{idno_len},{args_start},{args_len},{file_slot})?;"
        ),
        Sink::CgAct(index) => writeln!(out, "cgact(vm,st,{id},{here},{index})?;"),
        Sink::VarInfo(index) => writeln!(out, "varinfo(vm,st,{id},{here},{index})?;"),
        Sink::Branch(alt, end, opcode) => {
            writeln!(out, "branch(vm,st,{here},{alt},{end},{opcode},r{val})?;")
        }
        Sink::EndIf => writeln!(
            out,
            "st.if_stack.pop()?;st.base_a=st.if_stack.len() as u8;st.pc={};",
            here + 1
        ),
        Sink::Shift(v, string, push) => {
            let space = if *string { "Dollar" } else { "At" };
            writeln!(out, "vm.store.shift_1d(VarRef::new(VarSpace::{space},{v}),r{val}.max(0) as usize,{push}).ok()?;vm.varact_calls=vm.varact_calls.saturating_add(1);")
        }
        Sink::Else(next) => writeln!(
            out,
            "let end=st.if_stack.last()?.end_pc;st.pc=if r{val}!=0 {{{}}} else if {next}!=0 {{{next}}}else{{end}};",
            here + 1
        ),
        Sink::Blend => writeln!(out, "st.pc=st.if_stack.last()?.end_pc;"),
        Sink::Loop(end) => writeln!(out, "start_loop(st,{here},{end},r{val})?;"),
        Sink::EndLoop => writeln!(out, "next_loop(st,{})?;", here + 1),
        Sink::Call(index) => writeln!(out, "call(vm,st,{id},{here},{index})?;"),
        Sink::Return(start, len) => writeln!(out, "ret(vm,st,{id},{start},{len})?;"),
        Sink::Barrier => unreachable!(),
        _ => unreachable!("unsupported statement in fragmented loop"),
    }
    .unwrap();
    if matches!(
        stmt.sink,
        Sink::Declare(..)
            | Sink::Assign(..)
            | Sink::Array(..)
            | Sink::Shift(..)
            | Sink::StrParts { .. }
            | Sink::Cg { .. }
            | Sink::CgAct(_)
            | Sink::VarInfo(_)
    ) {
        writeln!(out, "st.pc={};", here + 1).unwrap();
    }
    values.commit(&stmt.sink, &ids, stmt.result);
    val
}

#[cfg(not(target_os = "horizon"))]
fn emit_fragmented_loop(out: &mut String, id: u32, pc: usize, body: &[Statement]) {
    let Sink::Loop(_) = body[0].sink else {
        unreachable!()
    };
    writeln!(
        out,
        "#[allow(unused_variables)] fn block_{id}_{pc}(vm:&mut Vm,st:&mut ExecState)->Option<()> {{let mut entry_pc=Some(st.pc);if st.pc!={pc} && st.loops.last().is_some_and(|frame|frame.limit<0) {{return None;}}"
    )
    .unwrap();
    writeln!(out, "if st.pc=={pc} {{").unwrap();
    let limit = emit_fragmented_statement(out, id, pc, &body[0], &mut BlockValues::default());
    writeln!(
        out,
        "entry_pc=None;if r{limit}<0 {{return Some(());}}}} loop {{if st.script_id!={id} {{return None;}} match st.pc {{"
    )
    .unwrap();
    let frames = loop_frames(pc, body);
    for (start, end) in loop_segments(body) {
        let (body_pc, loop_end) = frames[start].unwrap();
        writeln!(out, "{}=>{{if !st.loops.last().is_some_and(|frame|frame.body_pc=={body_pc} && frame.end_pc=={loop_end}) {{return None;}}", pc + start).unwrap();
        let mut values = BlockValues::default();
        for (i, stmt) in body[start..end].iter().enumerate() {
            let here = pc + start + i;
            let value = emit_fragmented_statement(out, id, here, stmt, &mut values);
            if matches!(stmt.sink, Sink::Call(..) | Sink::Return(..)) {
                writeln!(
                    out,
                    "if entry_pc!=Some({here}) {{hit(vm,{});}}return Some(());",
                    stmt.opcode
                )
                .unwrap();
            } else {
                writeln!(
                    out,
                    "if entry_pc!=Some({here}) {{hit(vm,{});}}entry_pc=None;",
                    stmt.opcode
                )
                .unwrap();
            }
            if matches!(stmt.sink, Sink::Loop(..)) {
                writeln!(out, "if r{value}<0 {{return Some(());}}").unwrap();
            }
        }
        out.push_str("}\n");
    }
    out.push_str("_=>return Some(())}}}\n");
}

#[cfg(yu_aot)]
pub(super) type Native = fn(&mut Vm, &mut ExecState) -> Option<()>;
#[cfg(yu_aot)]
type Runtime =
    fn(&mut Vm, &mut ExecState, &mut crate::task::TaskNode, &Cmd) -> Result<StepOutcome, VmError>;

#[cfg(yu_aot)]
type Link = fn(&mut Vm, &mut ExecState, &mut Chain) -> Flow;

#[cfg(yu_aot)]
#[derive(Clone, Copy)]
pub(super) enum Dispatch {
    Single(Native),
    Linked(Link),
}

#[cfg(yu_aot)]
pub(super) enum Flow {
    Next,
    Resume,
    Guard,
    Effect,
}

#[cfg(yu_aot)]
#[derive(Default)]
pub(super) struct Chain<'a> {
    profile: Option<&'a mut crate::vm::NativeProfile>,
    previous: Option<crate::vm::NativeSite>,
    blocks: usize,
}

#[cfg(yu_aot)]
impl Chain<'_> {
    #[inline(always)]
    fn step(
        &mut self,
        vm: &mut Vm,
        st: &mut ExecState,
        script: u32,
        pc: u32,
        opcode: u8,
        run: Native,
    ) -> Flow {
        let finished = run(vm, st).is_some();
        if !finished && (st.script_id, st.pc) == (script, pc) {
            if let Some(p) = self.profile.as_deref_mut() {
                *p.guards.entry((script, pc)).or_default() += 1;
            }
            return Flow::Guard;
        }
        if self.profile.is_some() {
            self.record((script, pc), (!finished).then_some((st.script_id, st.pc)));
        }
        vm.command_hits.add(opcode, 1);
        self.blocks += 1;
        if !vm.pending_effects.is_empty() {
            vm.cur_script = script;
            vm.cur_pc = pc;
            Flow::Effect
        } else if finished {
            Flow::Next
        } else {
            Flow::Resume
        }
    }

    #[inline(never)]
    fn record(&mut self, site: crate::vm::NativeSite, partial: Option<crate::vm::NativeSite>) {
        let p = self.profile.as_deref_mut().unwrap();
        *p.blocks.entry(site).or_default() += 1;
        if let Some(from) = self.previous.replace(site) {
            *p.edges.entry((from, site)).or_default() += 1;
        }
        if let Some(to) = partial {
            *p.partial.entry((site, to)).or_default() += 1;
        }
    }
}

#[cfg(yu_aot)]
impl Vm {
    #[inline]
    pub(in crate::vm) fn run_native_chain(&mut self, st: &mut ExecState) -> usize {
        if let Some(mut profile) = self.native_profile.take() {
            let blocks = self.native_chain(st, Some(&mut profile));
            self.native_profile = Some(profile);
            blocks
        } else {
            self.native_chain(st, None)
        }
    }

    #[inline(always)]
    fn native_chain(
        &mut self,
        st: &mut ExecState,
        mut profile: Option<&mut crate::vm::NativeProfile>,
    ) -> usize {
        debug_assert!(self.fused_commands.is_some());
        let before = self.command_hits.total;
        let mut chain = Chain {
            profile: profile.as_deref_mut(),
            ..Chain::default()
        };
        let mut indirect = 0u64;
        let exit = loop {
            let (script, pc) = (st.script_id, st.pc);
            let Some(Some(table)) = self.compiled.get(script as usize) else {
                break "missing_script";
            };
            let Some(op) = table.ops.get(pc as usize) else {
                break "outside_script";
            };
            let Plan::Native(index) = op.plan else {
                break match op.plan {
                    Plan::Generic => "handler",
                    _ => "planned",
                };
            };
            let opcode = op.opcode;
            indirect += 1;
            let flow = match table.native[index as usize].0 {
                Dispatch::Single(run) => chain.step(self, st, script, pc, opcode, run),
                Dispatch::Linked(run) => run(self, st, &mut chain),
            };
            match flow {
                Flow::Guard => break "guard",
                Flow::Effect => break "effect",
                Flow::Next | Flow::Resume => {}
            }
        };
        let blocks = chain.blocks;
        if indirect != 0 {
            let guards = u64::from(exit == "guard");
            self.aot_stats.native_indirect += indirect;
            self.aot_stats.native_direct += blocks as u64 + guards - indirect;
            self.aot_stats.native_guards += guards;
        }
        if blocks != 0 {
            if let Some(p) = profile {
                *p.lengths.entry(blocks).or_default() += 1;
                *p.exits.entry(((st.script_id, st.pc), exit)).or_default() += 1;
            }
            self.aot_stats.native += self.command_hits.total - before;
            self.aot_stats.native_blocks += blocks as u64;
            self.aot_stats.native_chains += 1;
        }
        blocks
    }

    pub(in crate::vm) fn bound_runtime(&self, id: u32, opcode: u8) -> Option<Runtime> {
        if self.fused_commands.is_none() || !self.compiled.get(id as usize)?.as_ref()?.from_archive
        {
            return None;
        }
        RUNTIME.get(opcode as usize).copied().flatten()
    }
}

#[cfg(yu_aot)]
type Entry<'a> = (usize, &'a str, Native, Option<(Link, &'a [usize])>);

#[cfg(yu_aot)]
include!(env!("YU_AOT_PATH"));

#[cfg(yu_aot)]
fn at(id: u16) -> VarRef {
    VarRef::new(VarSpace::At, id)
}

#[cfg(yu_aot)]
fn str_parts(
    vm: &mut Vm,
    st: &ExecState,
    id: u32,
    var: u16,
    start: u32,
    len: u8,
    declare: bool,
) -> Option<()> {
    let mut scratch = std::mem::take(&mut vm.str_scratch);
    let mut ok = vm.eval_str_parts_into(st, id, start, len, &mut scratch);
    if ok {
        let var = VarRef::new(VarSpace::Dollar, var);
        if declare {
            vm.store.reset_scalar_str(var, &scratch);
        } else {
            ok = vm.store.write_scalar_str(var, &scratch);
        }
    }
    vm.str_scratch = scratch;
    ok.then_some(())
}

#[cfg(yu_aot)]
#[allow(clippy::too_many_arguments)]
fn cg(
    vm: &mut Vm,
    st: &ExecState,
    id: u32,
    pc: u32,
    id_start: u32,
    id_len: u16,
    idno_start: u32,
    idno_len: u16,
    args_start: u32,
    args_len: u8,
    file_slot: u8,
) -> Option<()> {
    vm.apply_compiled_cg(
        st, id, pc, id_start, id_len, idno_start, idno_len, args_start, args_len, file_slot,
    )
    .then_some(())
}

#[cfg(yu_aot)]
#[allow(clippy::too_many_arguments)]
fn cgact(vm: &mut Vm, st: &ExecState, id: u32, pc: u32, index: u32) -> Option<()> {
    vm.apply_compiled_cgact(st, id, pc, index).then_some(())
}

#[cfg(yu_aot)]
fn varinfo(vm: &mut Vm, st: &ExecState, id: u32, _pc: u32, index: u32) -> Option<()> {
    vm.apply_compiled_varinfo(st, id, index).then_some(())
}

#[cfg(yu_aot)]
fn hit(vm: &mut Vm, opcode: u8) {
    vm.command_hits.add(opcode, 1);
    *vm.fused_commands.as_mut().expect("uncapped execution") += 1;
}

#[cfg(yu_aot)]
fn branch(
    vm: &mut Vm,
    st: &mut ExecState,
    pc: u32,
    alt: u32,
    end: u32,
    opcode: u8,
    cond: i64,
) -> Option<()> {
    if st.if_stack.len() >= NEST_LIMIT {
        return None;
    }
    if cond == 0 && opcode != 0 && alt == 0 {
        st.pc = end + 1;
        if end == pc + 1 {
            vm.command_hits.add(opcode, 1);
            return Some(());
        }
        hit(vm, opcode);
    } else {
        st.if_stack.push(IfFrame {
            entry_pc: pc,
            end_pc: end,
            base_a: st.base_a,
            loop_depth: st.loops.len(),
        });
        st.pc = if cond != 0 {
            pc + 1
        } else if alt != 0 {
            alt
        } else {
            end
        };
    }
    st.base_a = st.if_stack.len() as u8;
    Some(())
}

#[cfg(yu_aot)]
fn start_loop(st: &mut ExecState, pc: u32, end: u32, limit: i64) -> Option<()> {
    if st.loops.len() >= NEST_LIMIT {
        return None;
    }
    st.pc = pc + 1;
    enter_loop(st, pc, end, limit).ok()?;
    Some(())
}

#[cfg(yu_aot)]
#[allow(clippy::too_many_arguments)]
fn move_rows(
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
fn reset_rows(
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
fn scan_counted_prefix(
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
fn scan_prefix(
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

#[cfg(any(yu_aot, test))]
#[inline(always)]
fn scan_false_iterations(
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
fn next_loop(st: &mut ExecState, next: u32) -> Option<()> {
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

#[cfg(yu_aot)]
fn call(vm: &mut Vm, st: &mut ExecState, id: usize, pc: u32, index: usize) -> Option<()> {
    if sp_trace() || st.frames.len() > GOSUB_MAX_CALLS {
        return None;
    }
    let table = vm.compiled[id].as_ref()?;
    let plan = table.calls[index];
    let target = plan.target;
    vm.compiled
        .get(target.script_id as usize)?
        .as_ref()?
        .ops
        .get(target.pc as usize)?;
    let mut frame = st.alloc_frame(st.script_id, pc + 1, st.base_a);
    let start = plan.args_start as usize;
    for &arg in &table.call_args[start..start + usize::from(plan.args_len)] {
        let Some(v) = vm.eval_call_arg_value(st, id as u32, arg) else {
            st.recycle_frame(frame);
            return None;
        };
        frame.set_arg(arg.idx as usize, v);
    }
    frame.if_depth = st.if_stack.len();
    frame.loop_depth = st.loops.len();
    st.frames.push(frame);
    st.script_id = target.script_id;
    st.pc = target.pc;
    Some(())
}

#[cfg(yu_aot)]
fn ret(vm: &mut Vm, st: &mut ExecState, id: usize, start: usize, len: u8) -> Option<()> {
    if st.frames.len() <= 1 {
        return None;
    }
    let frame = st.frames.last()?;
    vm.compiled
        .get(frame.return_script as usize)?
        .as_ref()?
        .ops
        .get(frame.return_pc as usize)?;
    let mut values = smallvec::SmallVec::<[(u8, Value); 4]>::new();
    for arg in &vm.compiled[id].as_ref()?.call_args[start..start + usize::from(len)] {
        values.push((arg.idx, vm.eval_call_arg_value(st, id as u32, *arg)?));
    }
    let frame = st.frames.pop()?;
    st.script_id = frame.return_script;
    st.pc = frame.return_pc;
    st.base_a = frame.base_a;
    st.if_stack.truncate(frame.if_depth);
    st.loops.truncate(frame.loop_depth);
    st.clear_caller_ret();
    let caller = st.frames.last_mut().expect("caller");
    for (idx, val) in values {
        caller.set_ret(idx as usize, val);
    }
    st.recycle_frame(frame);
    Some(())
}

#[cfg(yu_aot)]
pub(super) fn load(vm: &Vm, id: u32) -> Option<(Vec<Op>, ScriptBuilder)> {
    if vm.other.is_some()
        || vm.data_loose
        || !*vm
            .archive_compatible
            .get_or_init(|| archive::abi(vm) == ABI)
    {
        return None;
    }
    let script = vm.tables.script(id)?;
    let (range, fingerprint, digest) = archive_slot(id)?;
    let bytes = include_bytes!(env!("YU_AOT_ARCHIVE")).get(range)?;
    if archive::fingerprint(script) != fingerprint || crate::sysvar_abi::sha256_hex(bytes) != digest
    {
        return None;
    }
    let (mut ops, builder) = archive::decode(bytes, script.group_count())?;
    if builder.windows.len() != script.windows.len() {
        return None;
    }
    if let Some(translations) = &vm.translation {
        for (i, op) in ops.iter_mut().enumerate() {
            let pc = i as u32;
            if translations.has_literals(id, pc)
                || (matches!(op.plan, Plan::Gosub(_)) && translations.has_call(id, pc))
                || (matches!(op.plan, Plan::LoopFill(_) | Plan::TransferRow { .. })
                    && (translations.has_literals(id, pc + 1)
                        || translations.has_literals(id, pc + 2)))
            {
                op.plan = Plan::Generic;
            } else if let Plan::If {
                fused_end_opcode, ..
            } = &mut op.plan
            {
                *fused_end_opcode = 0;
            }
        }
        fuse_if_end_ops(&mut ops);
    }
    Some((ops, builder))
}

#[cfg(yu_aot)]
pub(super) fn install(
    id: u32,
    ops: &mut [Op],
    builder: &ScriptBuilder,
    rows: &[RowCopy],
) -> Box<[(Dispatch, Op)]> {
    install_entries(entries(id), ops, builder, rows)
}

#[cfg(yu_aot)]
fn install_entries(
    entries: &[Entry<'_>],
    ops: &mut [Op],
    builder: &ScriptBuilder,
    rows: &[RowCopy],
) -> Box<[(Dispatch, Op)]> {
    let mut installed = Vec::new();
    let mut invalid = std::collections::BTreeSet::new();
    for &(pc, expected, run, _) in entries {
        let ir = native_block(ops, builder, rows, pc);
        if ir.is_empty() || format!("{ir:?}") != expected {
            invalid.insert(pc);
            continue;
        }
        installed.push((Dispatch::Single(run), ops[pc]));
        ops[pc].plan = Plan::Native((installed.len() - 1) as u32);
        if is_fragmented_loop(&ir) {
            for (start, _) in loop_segments(&ir) {
                let at = pc + start;
                installed.push((Dispatch::Single(run), ops[at]));
                ops[at].plan = Plan::Native((installed.len() - 1) as u32);
            }
        }
    }
    for &(pc, _, _, link) in entries.iter().rev() {
        let Some((run, targets)) = link else { continue };
        if targets.iter().any(|to| invalid.contains(to)) {
            invalid.insert(pc);
        } else if let Plan::Native(index) = ops[pc].plan {
            installed[index as usize].0 = Dispatch::Linked(run);
        }
    }
    installed.into_boxed_slice()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scalar(expr: ExprRef) -> Op {
        Op {
            opcode: 7,
            plan: Plan::LetScalar {
                var: VarRef::new(VarSpace::At, 1400),
                op: 0,
                value: expr,
            },
        }
    }

    #[cfg(not(target_os = "horizon"))]
    #[test]
    fn adjacent_row_reads_keep_column_guards_after_prior_writes() {
        let read = |column, dst| Statement {
            opcode: 7,
            regs: vec![Reg::Load(1400), Reg::Imm(column), Reg::Cell(1300, 0, 1)],
            result: 2,
            sink: Sink::Declare(dst),
        };
        let mut code = String::new();
        emit(
            &mut code,
            0,
            40,
            &[read(1, 1410), read(2, 1411), read(3, 1412)],
        );
        assert_eq!(code.matches("int_row_window::<3>").count(), 1);
        assert_eq!(code.matches("None=>vm.store.array_int_2d").count(), 3);
        assert!(code.find("st.pc=41;").unwrap() < code.find("cells[1]").unwrap());
        assert!(code.find("st.pc=42;").unwrap() < code.find("cells[2]").unwrap());
        for dst in [1300, 1400] {
            code.clear();
            emit(&mut code, 0, 40, &[read(1, dst), read(2, 1411)]);
            assert!(!code.contains("int_row_window"));
        }
    }

    #[test]
    fn constant_integer_expressions_fold_during_lowering() {
        let exprs = [
            ExprOp::ConstI32(7),
            ExprOp::ConstI32(5),
            ExprOp::Bin(0x2b),
            ExprOp::Neg,
        ];
        let stmt = lower(scalar(ExprRef::Code { start: 0, len: 4 }), &exprs).unwrap();
        assert_eq!(stmt.regs[stmt.result], Reg::Imm(-12));
        #[cfg(not(target_os = "horizon"))]
        {
            let mut generated = String::new();
            emit(&mut generated, 0, 0, &[stmt]);
            assert!(!generated.contains("int_binary("));
            assert!(!generated.contains("wrapping_neg"));
        }
    }

    #[test]
    fn string_array_literal_input_key_and_system_conditions_lower_natively() {
        let branch = |exprs: &[ExprOp]| {
            let stmt = lower(
                Op {
                    opcode: 30,
                    plan: Plan::If {
                        cond: ExprRef::Code {
                            start: 0,
                            len: exprs.len() as u16,
                        },
                        else_pc: 0,
                        end_pc: 9,
                        fused_end_opcode: 0,
                    },
                },
                exprs,
            )
            .unwrap();
            assert!(matches!(stmt.sink, Sink::Branch(0, 9, 0)));
            stmt
        };
        let literal = branch(&[
            ExprOp::LoadVar(VarRef::new(VarSpace::At, 1583)),
            ExprOp::StrArr1EqLit {
                var: 1193,
                span: 4,
                ne: true,
            },
        ]);
        assert_eq!(
            literal.regs[literal.result],
            Reg::StrArrLit(1193, 0, 4, true)
        );
        let input = branch(&[
            ExprOp::LoadVar(VarRef::new(VarSpace::At, 1499)),
            ExprOp::LoadVar(VarRef::new(VarSpace::At, 1500)),
            ExprOp::LoadArr2(VarRef::new(VarSpace::At, 1269)),
            ExprOp::LoadInp,
            ExprOp::ConstI32(0),
            ExprOp::Bin(62),
        ]);
        assert_eq!(input.regs[3], Reg::Input(2));
        let key = branch(&[
            ExprOp::LoadKeyCode(18),
            ExprOp::ConstI32(0),
            ExprOp::Bin(62),
        ]);
        assert_eq!(key.regs[0], Reg::KeyCode(18));
        let system = branch(&[ExprOp::LoadSys(91)]);
        assert_eq!(system.regs[system.result], Reg::SysInt(91));
        #[cfg(not(target_os = "horizon"))]
        {
            let mut generated = String::new();
            emit(&mut generated, 0, 0, &[literal, input, key, system]);
            assert!(generated.contains("array_str_1d(VarRef::new(VarSpace::Dollar,1193),r"));
            assert!(generated.contains("vm.input.inp(r"));
            assert!(generated.contains("vm.input.counter_code(18i64)"));
            assert!(generated.contains("if vm.other.is_some(){return None;}crate::sysvar::read(vm,st,VarRef::new(VarSpace::At,91),&[]).ok()?.as_int()?"));
            let mut values = BlockValues::default();
            values.live.insert(Reg::StrArrLit(1193, 0, 4, true), 7);
            values.live.insert(Reg::SysInt(1194), 8);
            values.commit(&Sink::Shift(1193, true, true), &[0], 0);
            assert!(!values.live.contains_key(&Reg::StrArrLit(1193, 0, 4, true)));
            values.commit(&Sink::Assign(1195, 0), &[0], 0);
            assert!(!values.live.contains_key(&Reg::SysInt(1194)));
        }
    }

    #[test]
    fn string_parts_stay_in_native_blocks_and_advance_pc() {
        let string = |declare| Op {
            opcode: 73,
            plan: if declare {
                Plan::DeclareStrParts {
                    var: VarRef::new(VarSpace::Dollar, 1500),
                    start: 3,
                    len: 3,
                }
            } else {
                Plan::LetStrParts {
                    var: VarRef::new(VarSpace::Dollar, 1500),
                    start: 0,
                    len: 3,
                }
            },
        };
        let ops = [
            scalar(ExprRef::Const(7)),
            string(false),
            string(true),
            scalar(ExprRef::Const(9)),
        ];
        let body = block(&ops, &[], 0);
        assert_eq!(body.len(), 4);
        assert!(matches!(
            body[1].sink,
            Sink::StrParts {
                var: 1500,
                start: 0,
                len: 3,
                declare: false
            }
        ));
        assert!(matches!(body[2].sink, Sink::StrParts { declare: true, .. }));
        #[cfg(not(target_os = "horizon"))]
        {
            let mut generated = String::new();
            emit(&mut generated, 67, 160, &body);
            assert!(generated.contains("str_parts(vm,st,67,1500,0,3,false)?;"));
            assert!(generated.contains("str_parts(vm,st,67,1500,3,3,true)?;"));
            assert!(generated.contains("st.pc=162;"));
            assert!(generated.contains("st.pc=163;"));
            generated.clear();
            emit_fragmented_statement(
                &mut generated,
                67,
                161,
                &body[1],
                &mut BlockValues::default(),
            );
            assert!(generated.contains("str_parts(vm,st,67,1500,0,3,false)?;"));
            assert!(generated.contains("st.pc=162;"));
        }
    }

    #[test]
    fn compiled_cg_stays_in_native_blocks_and_advances_pc() {
        let cg = Op {
            opcode: 1,
            plan: Plan::Cg {
                id_start: 10,
                id_len: 3,
                idno_start: 20,
                idno_len: 2,
                args_start: 30,
                args_len: 4,
                file_slot: u8::MAX,
            },
        };
        let ops = [scalar(ExprRef::Const(7)), cg, scalar(ExprRef::Const(9))];
        let body = block(&ops, &[], 0);
        assert_eq!(body.len(), 3);
        assert!(matches!(
            body[1].sink,
            Sink::Cg {
                id_start: 10,
                id_len: 3,
                idno_start: 20,
                idno_len: 2,
                args_start: 30,
                args_len: 4,
                file_slot: u8::MAX,
            }
        ));
        #[cfg(not(target_os = "horizon"))]
        {
            let mut generated = String::new();
            emit(&mut generated, 0, 40, &body);
            assert!(generated.contains("cg(vm,st,0,41,10,3,20,2,30,4,255)?;"));
            assert!(generated.contains("st.pc=42;"));
            generated.clear();
            emit_fragmented_statement(&mut generated, 0, 41, &body[1], &mut BlockValues::default());
            assert!(generated.contains("cg(vm,st,0,41,10,3,20,2,30,4,255)?;"));
            assert!(generated.contains("st.pc=42;"));
        }
    }

    #[test]
    fn compiled_cgact_stays_in_native_blocks_and_advances_pc() {
        let cgact = Op {
            opcode: 2,
            plan: Plan::CgAct(7),
        };
        let ops = [scalar(ExprRef::Const(7)), cgact, scalar(ExprRef::Const(9))];
        let body = block(&ops, &[], 0);
        assert_eq!(body.len(), 3);
        assert!(matches!(body[1].sink, Sink::CgAct(7)));
        #[cfg(not(target_os = "horizon"))]
        {
            let mut generated = String::new();
            emit(&mut generated, 0, 40, &body);
            assert!(generated.contains("cgact(vm,st,0,41,"));
            assert!(generated.contains("st.pc=42;"));
            generated.clear();
            emit_fragmented_statement(&mut generated, 0, 41, &body[1], &mut BlockValues::default());
            assert!(generated.contains("cgact(vm,st,0,41,"));
            assert!(generated.contains("st.pc=42;"));
        }
    }

    #[test]
    fn compiled_varinfo_stays_in_native_blocks_and_advances_pc() {
        let varinfo = Op {
            opcode: 2,
            plan: Plan::VarInfo(7),
        };
        let ops = [
            scalar(ExprRef::Const(7)),
            varinfo,
            scalar(ExprRef::Const(9)),
        ];
        let body = block(&ops, &[], 0);
        assert_eq!(body.len(), 3);
        assert!(matches!(body[1].sink, Sink::VarInfo(7)));
        #[cfg(not(target_os = "horizon"))]
        {
            let mut generated = String::new();
            emit(&mut generated, 0, 40, &body);
            assert!(generated.contains("varinfo(vm,st,0,41,7)?;"));
            assert!(generated.contains("st.pc=42;"));
            generated.clear();
            emit_fragmented_statement(&mut generated, 0, 41, &body[1], &mut BlockValues::default());
            assert!(generated.contains("varinfo(vm,st,0,41,7)?;"));
            assert!(generated.contains("st.pc=42;"));
        }
    }

    #[test]
    fn shift_block_reuses_position_and_stops_at_generic_commands() {
        let shift = |id| Op {
            opcode: 42,
            plan: Plan::Shift {
                var: VarRef::new(VarSpace::At, id),
                pos: 1489,
                push: true,
            },
        };
        let body = block(
            &[shift(1206), shift(1207), Op::GENERIC, shift(1208)],
            &[],
            0,
        );
        assert_eq!(body.len(), 2);
        assert!(matches!(body[1].sink, Sink::Shift(1207, false, true)));
        #[cfg(not(target_os = "horizon"))]
        {
            let mut code = String::new();
            emit(&mut code, 0, 0, &body);
            assert_eq!(code.matches("vm.store.scalar_int(at(1489))?").count(), 1);
            assert_eq!(code.matches("shift_1d(").count(), 2);
        }
    }

    #[cfg(yu_aot)]
    #[test]
    fn translated_target_disables_transitive_links_but_keeps_valid_blocks() {
        let cond = Op {
            opcode: 9,
            plan: Plan::If {
                cond: ExprRef::Const(1),
                else_pc: 0,
                end_pc: 4,
                fused_end_opcode: 0,
            },
        };
        let ops = [
            cond,
            cond,
            scalar(ExprRef::Const(7)),
            Op::GENERIC,
            Op::GENERIC,
        ];
        let builder = ScriptBuilder::default();
        let single: Native = |_, _| Some(());
        let linked: Link = |_, _, _| Flow::Next;
        let ir = [0, 1, 2].map(|pc| format!("{:?}", native_block(&ops, &builder, &[], pc)));
        let entries: [Entry; 3] = [
            (0, &ir[0], single, Some((linked, &[1]))),
            (1, &ir[1], single, Some((linked, &[2]))),
            (2, &ir[2], single, None),
        ];
        let original = install_entries(&entries, &mut ops.clone(), &builder, &[]);
        assert!(matches!(original[0].0, Dispatch::Linked(_)));
        let mut translated = ops;
        translated[2].plan = Plan::Generic;
        let installed = install_entries(&entries, &mut translated, &builder, &[]);
        assert_eq!(installed.len(), 2);
        assert!(installed
            .iter()
            .all(|(dispatch, _)| matches!(dispatch, Dispatch::Single(_))));
        assert!(matches!(translated[2].plan, Plan::Generic));
    }

    #[test]
    fn local_return_sites_follow_only_static_same_script_calls() {
        let target = |script_id| LabelTarget {
            script_id,
            pc: 20,
            base_a: 0,
            base_b: 0,
        };
        let call = |script_id| CallPlan {
            target: target(script_id),
            args_start: 0,
            args_len: 0,
        };
        let ops = [
            Op {
                opcode: 29,
                plan: Plan::Gosub(0),
            },
            Op {
                opcode: 29,
                plan: Plan::Gosub(1),
            },
            Op::GENERIC,
        ];
        let builder = ScriptBuilder {
            calls: vec![call(0), call(1)],
            ..ScriptBuilder::default()
        };
        assert_eq!(local_return_sites(0, &ops, &builder), [1].into());
    }

    #[test]
    fn static_if_control_ends_cover_else_and_blend() {
        let op = |plan| Op { opcode: 1, plan };
        let ops = [
            op(Plan::If {
                cond: ExprRef::Const(1),
                else_pc: 2,
                end_pc: 5,
                fused_end_opcode: 0,
            }),
            Op::GENERIC,
            op(Plan::ElseCond {
                cond: ExprRef::Const(0),
                next_pc: 4,
            }),
            Op::GENERIC,
            op(Plan::IfBlend),
            op(Plan::IfEnd),
        ];
        assert_eq!(if_control_ends(&ops), [(2, 5), (4, 5)].into());
    }

    #[cfg(not(target_os = "horizon"))]
    #[test]
    fn links_use_the_last_statements_static_if_end() {
        let stmt = |sink| Statement {
            opcode: 7,
            regs: Vec::new(),
            result: 0,
            sink,
        };
        let selected = vec![
            (200_000, 0, 0, vec![stmt(Sink::Branch(2, 4, 0))]),
            (
                200_000,
                0,
                2,
                vec![stmt(Sink::Assign(1400, 0)), stmt(Sink::Blend)],
            ),
            (200_000, 0, 4, vec![stmt(Sink::EndIf)]),
            (200_000, 0, 5, vec![stmt(Sink::Else(0))]),
            (200_000, 0, 7, vec![stmt(Sink::EndIf)]),
        ];
        let mut blend_code = String::new();
        let blend_links = emit_links(
            &mut blend_code,
            &selected[..3],
            &[((0, 3), 4)].into(),
            &std::collections::BTreeMap::new(),
            &std::collections::BTreeMap::new(),
        );
        assert_eq!(blend_links.get(&(0, 2)), Some(&vec![4]));
        assert!(blend_code.contains("fn link_0_2"));
        assert!(blend_code.contains("4=>c.step(vm,st,0,4,7,block_0_4)"));
        let mut else_code = String::new();
        let else_links = emit_links(
            &mut else_code,
            &selected[3..],
            &[((0, 5), 7)].into(),
            &std::collections::BTreeMap::new(),
            &std::collections::BTreeMap::new(),
        );
        assert_eq!(else_links.get(&(0, 5)), Some(&vec![7]));
        assert!(else_code.contains("fn link_0_5"));
        assert!(else_code.contains("7=>c.step(vm,st,0,7,7,block_0_7)"));
    }

    #[test]
    fn multi_value_return_uses_shared_native_sink() {
        let ret = Op {
            opcode: 7,
            plan: Plan::Return {
                rets_start: 3,
                rets_len: 2,
            },
        };
        let ops = [scalar(ExprRef::Const(7)), ret, scalar(ExprRef::Const(9))];
        let body = block(&ops, &[], 0);
        assert_eq!(body.len(), 2);
        assert!(matches!(body[1].sink, Sink::Return(3, 2)));
        #[cfg(not(target_os = "horizon"))]
        {
            let mut generated = String::new();
            emit(&mut generated, 0, 40, &body);
            assert!(generated.contains("ret(vm,st,0,3,2)?;"));
            generated.clear();
            emit_fragmented_statement(&mut generated, 0, 41, &body[1], &mut BlockValues::default());
            assert!(generated.contains("ret(vm,st,0,3,2)?;"));
        }
    }

    #[cfg(not(target_os = "horizon"))]
    #[test]
    fn return_links_resume_every_selected_local_call_site() {
        let stmt = |sink| Statement {
            opcode: 7,
            regs: Vec::new(),
            result: 0,
            sink,
        };
        let selected = vec![
            (200_000, 0, 5, vec![stmt(Sink::Assign(1400, 0))]),
            (200_000, 0, 10, vec![stmt(Sink::Return(0, 1))]),
            (200_000, 0, 15, vec![stmt(Sink::EndIf)]),
        ];
        let return_sites = [(0, [5, 15, 20].into())].into();
        let mut generated = String::new();
        let links = emit_links(
            &mut generated,
            &selected,
            &std::collections::BTreeMap::new(),
            &return_sites,
            &std::collections::BTreeMap::new(),
        );
        assert_eq!(links.get(&(0, 10)), Some(&vec![5, 15]));
        assert!(generated.contains("fn link_0_10"));
        assert!(generated.contains("5=>c.step(vm,st,0,5,7,block_0_5)"));
        assert!(generated.contains("15=>c.step(vm,st,0,15,7,block_0_15)"));
        assert!(!generated.contains("block_0_20"));
    }

    #[cfg(not(target_os = "horizon"))]
    #[test]
    fn call_links_enter_only_selected_same_script_callees() {
        let stmt = |sink| Statement {
            opcode: 7,
            regs: Vec::new(),
            result: 0,
            sink,
        };
        let selected = vec![
            (200_000, 0, 5, vec![stmt(Sink::Call(0))]),
            (200_000, 0, 10, vec![stmt(Sink::Call(1))]),
            (200_000, 0, 20, vec![stmt(Sink::EndIf)]),
        ];
        let target = |script_id| LabelTarget {
            script_id,
            pc: 20,
            base_a: 0,
            base_b: 0,
        };
        let call_targets = [((0, 5), target(0)), ((0, 10), target(1))].into();
        let mut generated = String::new();
        let links = emit_links(
            &mut generated,
            &selected,
            &std::collections::BTreeMap::new(),
            &std::collections::BTreeMap::new(),
            &call_targets,
        );
        assert_eq!(links.get(&(0, 5)), Some(&vec![20]));
        assert!(!links.contains_key(&(0, 10)));
        assert!(generated.contains("20=>c.step(vm,st,0,20,7,block_0_20)"));
        assert!(!generated.contains("20=>link_0_20"));
    }

    #[test]
    fn native_blocks_end_before_effects_and_after_branches() {
        let set = scalar(ExprRef::Const(5));
        let cond = Op {
            opcode: 9,
            plan: Plan::If {
                cond: ExprRef::Var(VarRef::new(VarSpace::At, 1400)),
                else_pc: 0,
                end_pc: 4,
                fused_end_opcode: 10,
            },
        };
        let script = [
            set,
            cond,
            set,
            Op::GENERIC,
            Op {
                opcode: 10,
                plan: Plan::IfEnd,
            },
        ];
        assert_eq!(block(&script, &[], 0).len(), 2);
        assert_eq!(block(&script, &[], 2).len(), 1);
        assert!(block(&script, &[], 3).is_empty());
        assert_ne!(
            block(&script, &[], 0),
            block(&[scalar(ExprRef::Const(6)), cond], &[], 0)
        );
    }

    #[cfg(not(target_os = "horizon"))]
    #[test]
    fn guarded_array_scan_requires_a_single_false_edge_to_loop_end() {
        let op = |plan| Op { opcode: 7, plan };
        let mut ops = [
            op(Plan::Loop {
                limit: ExprRef::Const(5),
                end_pc: 4,
            }),
            op(Plan::If {
                cond: ExprRef::Code { start: 0, len: 4 },
                else_pc: 0,
                end_pc: 3,
                fused_end_opcode: 7,
            }),
            Op::GENERIC,
            op(Plan::IfEnd),
            op(Plan::LoopEnd),
        ];
        let exprs = [
            ExprOp::LoadLc,
            ExprOp::LoadArr1(VarRef::new(VarSpace::At, 12)),
            ExprOp::ConstI32(0),
            ExprOp::Bin(0x3d),
        ];
        let generated = |ops: &[Op]| {
            let mut code = String::new();
            emit(&mut code, 0, 0, &block(ops, &exprs, 0));
            code
        };
        assert!(generated(&ops).contains("scan_prefix"));
        ops[4] = Op::GENERIC;
        assert!(!generated(&ops).contains("scan_prefix"));
        ops[4] = op(Plan::LoopEnd);
        if let Plan::If { else_pc, .. } = &mut ops[1].plan {
            *else_pc = 2;
        }
        assert!(!generated(&ops).contains("scan_prefix"));
    }

    #[test]
    fn guarded_scan_forwards_only_a_plain_loop_counter_assignment() {
        let op = |plan| Op { opcode: 7, plan };
        let mut ops = [
            op(Plan::Loop {
                limit: ExprRef::Const(3),
                end_pc: 5,
            }),
            scalar(ExprRef::Code { start: 0, len: 1 }),
            op(Plan::If {
                cond: ExprRef::Code { start: 1, len: 4 },
                else_pc: 0,
                end_pc: 4,
                fused_end_opcode: 7,
            }),
            Op::GENERIC,
            op(Plan::IfEnd),
            op(Plan::LoopEnd),
        ];
        let mut exprs = [
            ExprOp::LoadLc,
            ExprOp::LoadVar(VarRef::new(VarSpace::At, 1400)),
            ExprOp::LoadArr1(VarRef::new(VarSpace::At, 12)),
            ExprOp::ConstI32(0),
            ExprOp::Bin(0x3e),
        ];
        assert!(guarded_scan(&ops, &exprs, 0).is_some());
        exprs[1] = ExprOp::LoadVar(VarRef::new(VarSpace::At, 1401));
        assert!(guarded_scan(&ops, &exprs, 0).is_none());
        exprs[1] = ExprOp::LoadLc;
        assert!(guarded_scan(&ops, &exprs, 0).is_some());
        ops[1] = scalar(ExprRef::Const(1));
        assert!(guarded_scan(&ops, &exprs, 0).is_none());
    }

    #[test]
    fn scan_stops_before_match_and_preserves_outer_loop() {
        let mut st = ExecState::new(0, 1);
        enter_loop(&mut st, 0, 20, 5).unwrap();
        st.pc = 4;
        enter_loop(&mut st, 3, 8, 3).unwrap();
        assert_eq!(scan_false_iterations(&mut st, &[2, 1], 0x3c, None), 0);
        assert_eq!(scan_false_iterations(&mut st, &[2, 1, 2, 4], 0x3c, None), 2);
        assert_eq!((st.pc, st.loops[1].counter), (4, 3));
        st.loops[1].counter = 1;
        assert_eq!(
            scan_false_iterations(&mut st, &[1, 1, 1, 1], 0x3d, Some(0)),
            3
        );
        assert_eq!((st.pc, st.loops.len(), st.loops[0].counter), (9, 1, 1));
        enter_loop(&mut st, 9, 14, 0).unwrap();
        assert_eq!(scan_false_iterations(&mut st, &[0], 0x3d, Some(0)), 0);
        assert_eq!(st.pc, 14);
    }

    #[test]
    fn straight_line_block_stops_before_an_independently_compiled_loop() {
        let ops = [
            scalar(ExprRef::Const(4)),
            Op {
                opcode: 41,
                plan: Plan::Loop {
                    limit: ExprRef::Const(3),
                    end_pc: 3,
                },
            },
            scalar(ExprRef::Const(7)),
            Op {
                opcode: 44,
                plan: Plan::LoopEnd,
            },
        ];
        assert_eq!(block(&ops, &[], 0).len(), 1);
        assert_eq!(block(&ops, &[], 1).len(), 3);
    }

    #[test]
    fn structured_loop_includes_the_back_edge_and_checks_nested_branches() {
        let op = |plan| Op { opcode: 1, plan };
        let mut ops = [
            op(Plan::Loop {
                limit: ExprRef::Const(5),
                end_pc: 5,
            }),
            scalar(ExprRef::Const(1)),
            op(Plan::If {
                cond: ExprRef::Const(1),
                else_pc: 0,
                end_pc: 4,
                fused_end_opcode: 1,
            }),
            scalar(ExprRef::Var(VarRef::new(VarSpace::At, 1400))),
            op(Plan::IfEnd),
            op(Plan::LoopEnd),
        ];
        assert_eq!(block(&ops, &[], 0).len(), 6);
        ops[3] = op(Plan::Gosub(0));
        #[cfg(not(target_os = "horizon"))]
        assert!(is_fragmented_loop(&block(&ops, &[], 0)));
        ops[3] = op(Plan::Loop {
            limit: ExprRef::Const(1),
            end_pc: 5,
        });
        assert_eq!(block(&ops, &[], 0).len(), 1);
        ops[3] = scalar(ExprRef::Const(2));
        ops[5] = Op::GENERIC;
        assert_eq!(block(&ops, &[], 0).len(), 1);
    }

    #[test]
    fn host_commands_split_a_loop_without_splitting_its_back_edge() {
        let ops = [
            Op {
                opcode: 41,
                plan: Plan::Loop {
                    limit: ExprRef::Const(5),
                    end_pc: 4,
                },
            },
            scalar(ExprRef::Const(1)),
            Op::GENERIC,
            scalar(ExprRef::Const(2)),
            Op {
                opcode: 44,
                plan: Plan::LoopEnd,
            },
        ];
        let body = block(&ops, &[], 0);
        assert_eq!(body.len(), 5);
        assert!(body.iter().any(|stmt| stmt.sink == Sink::Barrier));
        assert_eq!(loop_segments(&body), vec![(1, 2), (3, 4), (4, 5)]);
        #[cfg(not(target_os = "horizon"))]
        {
            let mut generated = String::new();
            emit(&mut generated, 0, 0, &body);
            assert_eq!(generated.matches("start_loop(").count(), 1);
            assert_eq!(generated.matches("next_loop(").count(), 1);
            assert!(generated.contains("match st.pc"));
            assert!(generated.contains("frame.limit<0"));
            assert!(generated.contains("frame.body_pc==1 && frame.end_pc==4"));
        }
        #[cfg(yu_aot)]
        {
            let single: Native = |_, _| Some(());
            let expected = format!("{body:?}");
            let entries = [(0, expected.as_str(), single, None)];
            let mut installed_ops = ops;
            let installed =
                install_entries(&entries, &mut installed_ops, &ScriptBuilder::default(), &[]);
            assert_eq!(installed.len(), 4);
            for pc in [0, 1, 3, 4] {
                assert!(matches!(installed_ops[pc].plan, Plan::Native(_)));
            }
            assert!(matches!(installed_ops[2].plan, Plan::Generic));
            assert_eq!(installed_ops[2].opcode, Op::GENERIC.opcode);
        }
    }

    #[test]
    fn nested_loop_uses_the_innermost_frame_at_each_native_segment() {
        let op = |plan| Op { opcode: 1, plan };
        let ops = [
            op(Plan::Loop {
                limit: ExprRef::Const(2),
                end_pc: 6,
            }),
            scalar(ExprRef::Const(1)),
            op(Plan::Loop {
                limit: ExprRef::Const(3),
                end_pc: 4,
            }),
            Op::GENERIC,
            op(Plan::LoopEnd),
            scalar(ExprRef::Const(2)),
            op(Plan::LoopEnd),
        ];
        let body = block(&ops, &[], 0);
        assert_eq!(body.len(), 7);
        assert_eq!(body[2].sink, Sink::Loop(4));
        assert_eq!(body[3].sink, Sink::Barrier);
        assert_eq!(body[4].sink, Sink::EndLoop);
        assert_eq!(loop_segments(&body), vec![(1, 3), (4, 5), (5, 6), (6, 7)]);
        let frames = loop_frames(0, &body);
        assert_eq!(frames[2], Some((1, 6)));
        assert_eq!(frames[4], Some((3, 4)));
        assert_eq!(frames[5], Some((1, 6)));
        #[cfg(not(target_os = "horizon"))]
        {
            let mut generated = String::new();
            emit(&mut generated, 0, 0, &body);
            assert!(generated.contains("frame.body_pc==3 && frame.end_pc==4"));
            assert_eq!(generated.matches("start_loop(").count(), 2);
            assert_eq!(generated.matches("next_loop(").count(), 2);
        }
    }

    #[cfg(not(target_os = "horizon"))]
    #[test]
    fn reused_index_and_arithmetic_follow_array_and_index_writes() {
        let idx = VarRef::new(VarSpace::At, 1401);
        let array = VarRef::new(VarSpace::At, 1402);
        let exprs = [
            ExprOp::LoadVar(idx),
            ExprOp::LoadArr1(array),
            ExprOp::ConstI32(1),
            ExprOp::Bin(0x2b),
            ExprOp::LoadVar(idx),
            ExprOp::ConstI32(5),
        ];
        let read = scalar(ExprRef::Code { start: 0, len: 4 });
        let write = Op {
            opcode: 7,
            plan: Plan::LetArray {
                var: array,
                dims: 1,
                op: 0,
                code_len: 2,
                code_start: 4,
            },
        };
        let bump = Op {
            opcode: 7,
            plan: Plan::LetScalar {
                var: idx,
                op: 1,
                value: ExprRef::Const(1),
            },
        };
        let mut code = String::new();
        emit(
            &mut code,
            0,
            0,
            &block(&[read, read, write, read, bump, read], &exprs, 0),
        );
        assert_eq!(code.matches("vm.store.scalar_int(at(1401))?").count(), 2);
        assert_eq!(code.matches("vm.store.array_int_1d(at(1402)").count(), 2);
        assert_eq!(code.matches("int_binary(").count(), 3);
    }

    #[cfg(not(target_os = "horizon"))]
    #[test]
    fn scalar_forwarding_stops_after_a_compound_update() {
        let var = VarRef::new(VarSpace::At, 1400);
        let ops = [
            scalar(ExprRef::Const(3)),
            scalar(ExprRef::Var(var)),
            Op {
                opcode: 7,
                plan: Plan::LetScalar {
                    var,
                    op: 1,
                    value: ExprRef::Const(4),
                },
            },
            scalar(ExprRef::Var(var)),
        ];
        let mut generated = String::new();
        emit(&mut generated, 0, 0, &block(&ops, &[], 0));
        assert_eq!(
            generated
                .matches("write_scalar_int_op(at(1400),0,r0)")
                .count(),
            2
        );
        assert_eq!(
            generated.matches("vm.store.scalar_int(at(1400))?").count(),
            1
        );
    }

    #[cfg(yu_aot)]
    #[test]
    fn loop_back_edge_and_zero_limit_restore_outer_loop() {
        let mut st = ExecState::new(0, 4);
        st.base_a = 2;
        start_loop(&mut st, 4, 10, 2).unwrap();
        start_loop(&mut st, 5, 8, 0).unwrap();
        assert_eq!(st.pc, 8);
        next_loop(&mut st, 9).unwrap();
        assert_eq!((st.pc, st.loops.len()), (9, 1));
        st.base_a = 0;
        next_loop(&mut st, 11).unwrap();
        assert_eq!((st.pc, st.base_a, st.loops[0].counter), (5, 2, 2));
        next_loop(&mut st, 11).unwrap();
        assert!(st.loops.is_empty());
        assert_eq!(st.pc, 11);
    }

    #[test]
    fn pure_reads_share_registers_only_within_a_statement() {
        let load = ExprOp::LoadVar(VarRef::new(VarSpace::At, 1400));
        let set = scalar(ExprRef::Code { start: 0, len: 3 });
        let body = block(&[set, set], &[load, load, ExprOp::Bin(0x2b)], 0);
        assert_eq!(body.len(), 2);
        for stmt in body {
            assert_eq!(stmt.regs, [Reg::Load(1400), Reg::Binary(0x2b, 0, 0)]);
        }
        let system = scalar(ExprRef::Code { start: 0, len: 1 });
        let exprs = [ExprOp::LoadSys(1)];
        let body = block(&[system, system], &exprs, 0);
        assert_eq!(body.len(), 2);
        #[cfg(not(target_os = "horizon"))]
        {
            let mut generated = String::new();
            emit(&mut generated, 0, 0, &body);
            assert_eq!(generated.matches("sysvar::read(").count(), 2);
        }
        assert!(lower(set, &[load, ExprOp::Bin(0x2b), load]).is_none());
    }
}
