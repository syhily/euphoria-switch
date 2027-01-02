use std::fmt::Write;

use crate::vm::plan::aot::BlockValues;
use crate::vm::plan::aot::Reg;
use crate::vm::plan::aot::Sink;
use crate::vm::plan::aot::Statement;
use crate::vm::plan::aot::control_flow::is_loop;
use crate::vm::plan::aot::loop_frames;
use crate::vm::plan::aot::loop_segments;

pub fn is_fragmented_loop(body: &[Statement]) -> bool {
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
        }) || body.iter().skip(1).any(|stmt| matches!(stmt.sink, Sink::Loop(..))))
}

pub fn emit_fragmented_statement(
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
                "i64::from((vm.str_sys_slice(st,{which},r{i})?==vm.plans.compiled[{id}].as_ref()?.str_bytes({span}))^{ne})"
            ),
            Reg::StrArrEq(arr, i, var, ne) => format!(
                "i64::from((vm.store.array_str_1d(VarRef::new(VarSpace::Dollar,{arr}),r{i})?==vm.store.scalar_str(VarRef::new(VarSpace::Dollar,{var}))?)^{ne})"
            ),
            Reg::StrArrLit(arr, i, span, ne) => format!(
                "i64::from((vm.store.array_str_1d(VarRef::new(VarSpace::Dollar,{arr}),r{i})?==vm.plans.compiled[{id}].as_ref()?.str_bytes({span}))^{ne})"
            ),
            Reg::Input(i) => format!("vm.inputs.input.inp(r{i}).ok()?"),
            Reg::KeyCode(code) => format!("vm.inputs.input.counter_code({code}i64)"),
            Reg::SysInt(sys) => {
                format!("{{crate::sysvar::read(vm,st,VarRef::new(VarSpace::At,{sys}),&[]).ok()?.as_int()?}}")
            }
            Reg::StrArr2Lit(arr, a, b, span, ne) => format!(
                "i64::from((vm.store.array_str_2d(VarRef::new(VarSpace::Dollar,{arr}),r{a},r{b})?==vm.plans.compiled[{id}].as_ref()?.str_bytes({span}))^{ne})"
            ),
            Reg::StrArr2Var(arr, a, b, var, ne) => format!(
                "i64::from((vm.store.array_str_2d(VarRef::new(VarSpace::Dollar,{arr}),r{a},r{b})?==vm.store.scalar_str(VarRef::new(VarSpace::Dollar,{var}))?)^{ne})"
            ),
            Reg::StrVarLit(var, span, ne) => format!(
                "i64::from((vm.store.scalar_str(VarRef::new(VarSpace::Dollar,{var}))?==vm.plans.compiled[{id}].as_ref()?.str_bytes({span}))^{ne})"
            ),
            Reg::StrVarEqVar(lhs, rhs, ne) => format!(
                "i64::from((vm.store.scalar_str(VarRef::new(VarSpace::Dollar,{lhs}))?==vm.store.scalar_str(VarRef::new(VarSpace::Dollar,{rhs}))?)^{ne})"
            ),
            Reg::StrArrArr(l, a, r, b, ne) => format!(
                "i64::from((vm.store.array_str_1d(VarRef::new(VarSpace::Dollar,{l}),r{a})?==vm.store.array_str_1d(VarRef::new(VarSpace::Dollar,{r}),r{b})?)^{ne})"
            ),
            Reg::StrSysVar(which, i, var, ne) => format!(
                "i64::from((vm.str_sys_slice(st,{which},r{i})?==vm.store.scalar_str(VarRef::new(VarSpace::Dollar,{var}))?)^{ne})"
            ),
            Reg::CountCode(code) => format!("vm.inputs.input.count_code({code})"),
            Reg::MouseX => "vm.inputs.input.cursor().0".into(),
            Reg::MouseY => "vm.inputs.input.cursor().1".into(),
            Reg::NdIndex(v, idx) => {
                let args = idx
                    .iter()
                    .map(|i| format!("r{}", ids[*i]))
                    .collect::<Vec<_>>()
                    .join(",");
                format!("vm.store.array_int_nd(at({v}),&[{args}])?")
            }
            Reg::SysArr(sys, idx) => {
                let args = idx
                    .iter()
                    .map(|i| format!("r{}", ids[*i]))
                    .collect::<Vec<_>>()
                    .join(",");
                format!("{{crate::sysvar::read(vm,st,at({sys}),&[{args}]).ok()?.as_int()?}}")
            }
            Reg::ConstPool(idx) => format!("vm.plans.compiled[{id}].as_ref()?.ints[{idx}]"),
            Reg::ArgFlag(slot) => format!("i64::from(st.frames.last().map_or(0,|f|f.arg_flags[{slot}]))"),
            Reg::RetFlag(slot) => format!("i64::from(st.frames.last().map_or(0,|f|f.ret_flags[{slot}]))"),
            Reg::TaskInt(slot) => format!("st.task_ints[{slot}]"),
            Reg::Counter => "st.loops.last().map_or(0,|l|l.counter)".into(),
            Reg::Param(ret, slot) => format!(
                "match &st.frames.last()?.{}[{slot}] {{None=>0,Some(Value::Int(v))=>*v,_=>return None}}",
                if *ret { "ret" } else { "args" }
            ),
            Reg::Binary(op, a, b) => format!("int_binary({op},r{a},r{b})"),
            Reg::Negate(a) => format!("r{a}.wrapping_neg()"),
        };
        let _ = writeln!(out, "let r{r}:i64={rhs};let _=r{r};");
        values.live.insert(reg, r);
    }
    let val = ids.get(stmt.result).copied().unwrap_or_default();
    let _ = match &stmt.sink {
        Sink::Declare(v) => writeln!(out, "vm.store.reset_scalar_int(at({v}),r{val});"),
        Sink::Assign(v, op) => writeln!(
            out,
            "if !vm.store.write_scalar_int_op(at({v}),{op},r{val}) {{return None;}}"
        ),
        Sink::Array(v, op, indices) => {
            let args: Vec<String> = indices.iter().map(|&i| format!("r{}", ids[i])).collect();
            match args.as_slice() {
                [a] => {
                    writeln!(
                        out,
                        "if !vm.store.write_array_1d_int_op(at({v}),{a},{op},r{val}) {{return None;}}"
                    )
                }
                [a, b] => writeln!(
                    out,
                    "if !vm.store.write_array_2d_int_op(at({v}),{a},{b},{op},r{val}) {{return None;}}"
                ),
                _ => {
                    let args = args.join(",");
                    writeln!(
                        out,
                        "if !vm.store.write_array_int_op(at({v}),&[{args}],{op},r{val}) {{return None;}}"
                    )
                }
            }
        }
        Sink::StrArray {
            var,
            parts_start,
            parts_len,
            indices,
        } => {
            let args: Vec<String> = indices.iter().map(|&i| format!("r{}", ids[i])).collect();
            writeln!(
                out,
                "str_array(vm,st,{id},{var},&[{}],{parts_start},{parts_len})?;",
                args.join(",")
            )
        }
        Sink::StrParts {
            var,
            start,
            len,
            declare,
        } => writeln!(out, "str_parts(vm,st,{id},{var},{start},{len},{declare})?;"),
        Sink::Cg {
            id_start,
            id_len,
            idno_start,
            idno_len,
            args_start,
            args_len,
            file_slot,
        } => writeln!(
            out,
            "cg(vm,st,{id},{here},CompiledCgSpans{{id_start:{id_start},id_len:{id_len},idno_start:{idno_start},idno_len:{idno_len},args_start:{args_start},args_len:{args_len},file_slot:{file_slot}}})?;"
        ),
        Sink::CgAct(index) => writeln!(out, "cgact(vm,st,{id},{here},{index})?;"),
        Sink::VarInfo(index) => writeln!(out, "varinfo(vm,st,{id},{here},{index})?;"),
        Sink::DeclareFloat(var, pool_idx) => {
            writeln!(
                out,
                "vm.store.reset_scalar_float(at({var}),f64::from_bits(vm.plans.compiled[{id}].as_ref()?.ints[{pool_idx}] as u64));"
            )
        }
        Sink::StrLit { var, span, declare } => {
            writeln!(
                out,
                "{{let b=vm.plans.compiled[{id}].as_ref()?.str_bytes({span});let v=VarRef::new(VarSpace::Dollar,{var});if {declare} {{vm.store.reset_scalar_str(v,b);}}else if !vm.store.write_scalar_str(v,b) {{return None;}}}}"
            )
        }
        Sink::StrVar { dst, src, declare } => {
            let func = if *declare {
                "reset_scalar_str_from"
            } else {
                "copy_scalar_str"
            };
            writeln!(
                out,
                "if !vm.store.{func}(VarRef::new(VarSpace::Dollar,{dst}),VarRef::new(VarSpace::Dollar,{src})) {{return None;}}"
            )
        }
        Sink::Noop => Ok(()),
        Sink::ElseAlways => writeln!(out, "st.if_stack.last()?;"),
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
            writeln!(
                out,
                "vm.store.shift_1d(VarRef::new(VarSpace::{space},{v}),r{val}.max(0) as usize,{push}).ok()?;"
            )
        }
        Sink::Else(next) => {
            if *next == 0 {
                writeln!(
                    out,
                    "let end=st.if_stack.last()?.end_pc;st.pc=if r{val}!=0 {{{}}}else{{end}};",
                    here + 1
                )
            } else {
                writeln!(
                    out,
                    "st.if_stack.last()?;st.pc=if r{val}!=0 {{{}}}else{{{next}}};",
                    here + 1
                )
            }
        }
        Sink::Blend => writeln!(out, "st.pc=st.if_stack.last()?.end_pc;"),
        Sink::Loop(end) => writeln!(out, "start_loop(st,{here},{end},r{val})?;"),
        Sink::EndLoop => writeln!(out, "next_loop(st,{})?;", here + 1),
        Sink::Call(index) => writeln!(out, "call(vm,st,{id},{here},{index})?;"),
        Sink::Return(start, len) => writeln!(out, "ret(vm,st,{id},{start},{len})?;"),
        Sink::Barrier => unreachable!(),
        _ => unreachable!("unsupported statement in fragmented loop"),
    };
    if matches!(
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
    ) {
        let _ = writeln!(out, "st.pc={};", here + 1);
    }
    values.commit(&stmt.sink, &ids, stmt.result);
    val
}

pub(super) fn emit_fragmented_loop(
    out: &mut String,
    id: u32,
    pc: usize,
    body: &[Statement],
    _label_pcs: &std::collections::BTreeSet<usize>,
) {
    let Some(Statement {
        sink: Sink::Loop(_), ..
    }) = body.first()
    else {
        return;
    };
    let _ = writeln!(
        out,
        "fn block_{id}_{pc}(vm:&mut Vm,st:&mut ExecState)->Option<()> {{let _=&*vm;let mut entry_pc=Some(st.pc);if st.pc!={pc} && st.loops.last().is_some_and(|frame|frame.limit<0) {{return None;}}"
    );
    let _ = writeln!(out, "if st.pc=={pc} {{");
    let limit = emit_fragmented_statement(out, id, pc, &body[0], &mut BlockValues::default());
    let _ = writeln!(
        out,
        "entry_pc=None;if r{limit}<0 {{return Some(());}}}} loop {{if st.script_id!={id} {{return None;}} match st.pc {{"
    );
    let frames = loop_frames(pc, body);
    for (start, end) in loop_segments(body) {
        let Some((body_pc, loop_end)) = frames[start] else {
            continue;
        };
        let _ = writeln!(
            out,
            "{}=>{{if !st.loops.last().is_some_and(|frame|frame.body_pc=={body_pc} && frame.end_pc=={loop_end}) {{return None;}}",
            pc + start
        );
        let mut values = BlockValues::default();
        for (i, stmt) in body[start..end].iter().enumerate() {
            let here = pc + start + i;
            let value = emit_fragmented_statement(out, id, here, stmt, &mut values);
            if matches!(stmt.sink, Sink::Call(..) | Sink::Return(..)) {
                let _ = writeln!(
                    out,
                    "if entry_pc!=Some({here}) {{*vm.plans.fused_commands.as_mut()? += 1;}}return Some(());",
                );
            } else {
                let _ = writeln!(
                    out,
                    "if entry_pc!=Some({here}) {{*vm.plans.fused_commands.as_mut()? += 1;}}entry_pc=None;",
                );
            }
            if matches!(stmt.sink, Sink::Loop(..)) {
                let _ = writeln!(out, "if r{value}<0 {{return Some(());}}");
            }
        }
        out.push_str("}\n");
    }
    out.push_str("_=>return Some(())}}}\n");
}
