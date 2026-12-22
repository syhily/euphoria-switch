use std::fmt::Write;

use crate::vm::plan::aot::BlockValues;
use crate::vm::plan::aot::Reg;
use crate::vm::plan::aot::Sink;
use crate::vm::plan::aot::Statement;
use crate::vm::plan::aot::control_flow::is_loop;
use crate::vm::plan::aot::fragmented::emit_fragmented_loop;
use crate::vm::plan::aot::is_fragmented_loop;
use crate::vm::plan::aot::rows::row_run;

pub fn emit(out: &mut String, id: u32, pc: usize, body: &[Statement]) {
    if is_fragmented_loop(body) {
        emit_fragmented_loop(out, id, pc, body);
        return;
    }
    let _ = writeln!(
        out,
        "fn block_{id}_{pc}(vm:&mut Vm,st:&mut ExecState)->Option<()> {{let _=&*vm;let _=&*st;"
    );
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
                            let _ = writeln!(
                                out,
                                "let row{i}=vm.store.int_row_window::<{len}>(at({v}),r{a},r{b} as usize);"
                            );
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
                Reg::SysInt(sys) => {
                    format!("{{crate::sysvar::read(vm,st,VarRef::new(VarSpace::At,{sys}),&[]).ok()?.as_int()?}}")
                }
                Reg::StrArr2Lit(arr, a, b, span, ne) => format!(
                    "i64::from((vm.store.array_str_2d(VarRef::new(VarSpace::Dollar,{arr}),r{a},r{b})?==vm.compiled[{id}].as_ref()?.str_bytes({span}))^{ne})"
                ),
                Reg::StrArr2Var(arr, a, b, var, ne) => format!(
                    "i64::from((vm.store.array_str_2d(VarRef::new(VarSpace::Dollar,{arr}),r{a},r{b})?==vm.store.scalar_str(VarRef::new(VarSpace::Dollar,{var}))?)^{ne})"
                ),
                Reg::StrVarLit(var, span, ne) => format!(
                    "i64::from((vm.store.scalar_str(VarRef::new(VarSpace::Dollar,{var}))?==vm.compiled[{id}].as_ref()?.str_bytes({span}))^{ne})"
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
                Reg::CountCode(code) => format!("vm.input.count_code({code})"),
                Reg::MouseX => "vm.input.cursor().0".into(),
                Reg::MouseY => "vm.input.cursor().1".into(),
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
                Reg::ConstPool(idx) => format!("vm.compiled[{id}].as_ref()?.ints[{idx}]"),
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
            Sink::Shift(v, string, push) => {
                let space = if *string { "Dollar" } else { "At" };
                writeln!(
                    out,
                    "vm.store.shift_1d(VarRef::new(VarSpace::{space},{v}),r{val}.max(0) as usize,{push}).ok()?;"
                )
            }
            Sink::Array(v, op, indices) => {
                let args: Vec<String> = indices.iter().map(|&i| format!("r{}", ids[i])).collect();
                match args.as_slice() {
                    [a] => writeln!(
                        out,
                        "if !vm.store.write_array_1d_int_op(at({v}),{a},{op},r{val}) {{return None;}}"
                    ),
                    [a, b] => {
                        writeln!(
                            out,
                            "if !vm.store.write_array_2d_int_op(at({v}),{a},{b},{op},r{val}) {{return None;}}"
                        )
                    }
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
            Sink::DeclareFloat(var, pool_idx) => {
                writeln!(
                    out,
                    "vm.store.reset_scalar_float(at({var}),f64::from_bits(vm.compiled[{id}].as_ref()?.ints[{pool_idx}] as u64));"
                )
            }
            Sink::StrLit { var, span, declare } => {
                writeln!(
                    out,
                    "{{let b=vm.compiled[{id}].as_ref()?.str_bytes({span});let v=VarRef::new(VarSpace::Dollar,{var});if {declare} {{vm.store.reset_scalar_str(v,b);}}else if !vm.store.write_scalar_str(v,b) {{return None;}}}}"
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
            Sink::CgAct(index) => writeln!(out, "cgact(vm,st,{id},{here},{index})?;"),
            Sink::VarInfo(index) => writeln!(out, "varinfo(vm,st,{id},{here},{index})?;"),
            Sink::Branch(alt, end, opcode) => writeln!(out, "branch(vm,st,{here},{alt},{end},{opcode},r{val})?;"),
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
            Sink::EndIf => writeln!(out, "st.if_stack.pop()?;st.base_a=st.if_stack.len() as u8;"),
            Sink::Blend => writeln!(out, "st.pc=st.if_stack.last()?.end_pc;"),
            Sink::Loop(end) => writeln!(out, "start_loop(st,{here},{end},r{val})?;"),
            Sink::MoveRows {
                base,
                indices,
                arrays,
                start,
                count,
                hits,
                end,
            } => writeln!(
                out,
                "move_rows(vm,st,r{val},{base},{indices:?},&{arrays:?}.map(at),MoveRowsChunk{{start:{start},count:{count},hits:{hits:?}}})?;st.pc={};",
                end + 1
            ),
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
                let _ = writeln!(out, "start_loop(st,{here},{end},r{val})?;");
                if let Some((var, opcode)) = counter {
                    writeln!(
                        out,
                        "scan_counted_prefix(vm,st,{array},{op},{constant:?},{hits:?},({var},{opcode}));"
                    )
                } else {
                    writeln!(out, "scan_prefix(vm,st,{array},{op},{constant:?},{hits:?});")
                }
            }
            Sink::EndLoop => writeln!(out, "next_loop(st,{})?;", here + 1),
            Sink::LoopFill {
                var,
                strings,
                lc_offset,
                value_int,
                value_span,
                row_index,
                let_opcode,
                loopend_opcode,
            } => {
                let row_expr = match row_index {
                    Some(idx) => format!("Some(r{})", ids[*idx]),
                    None => "None".to_string(),
                };
                writeln!(
                    out,
                    "loop_fill_native(vm,st,{id},{here},{var},{strings},{lc_offset},{value_int}i64,{value_span},{let_opcode},{loopend_opcode},r{val},{row_expr})?;"
                )
            }
            Sink::TransferRow {
                src,
                dst,
                src_row,
                dst_row,
                strings,
                count,
                assign,
                end,
            } => {
                writeln!(
                    out,
                    "transfer_row_native(vm,st,{here},{src},{dst},{src_row},{dst_row},{strings},{count},{assign},{end})?;"
                )
            }
            Sink::Barrier => unreachable!(),
            Sink::Call(index) => writeln!(out, "call(vm,st,{id},{here},{index})?;"),
            Sink::Return(start, len) => writeln!(out, "ret(vm,st,{id},{start},{len})?;"),
        };
        if stmt.sink.advances_pc_implicitly() {
            let _ = writeln!(out, "st.pc={};", here + 1);
        }
        if i > 0 {
            let _ = writeln!(out, "hit(vm,{});", stmt.opcode);
        }
        values.commit(&stmt.sink, &ids, stmt.result);
        match stmt.sink {
            Sink::Loop(end) if loop_body => {
                let _ = writeln!(out, "if r{val}<0 {{return Some(());}} loop {{ if st.pc != {end} {{");
            }
            Sink::Branch(..) if loop_body => {
                let _ = writeln!(out, "if st.pc=={} {{", here + 1);
            }
            Sink::EndIf if loop_body => {
                out.push_str("}\n");
            }
            Sink::EndLoop if loop_body => {
                let _ = writeln!(out, "if st.pc != {} {{break;}} }}", pc + 1);
            }
            _ => {}
        }
    }
    out.push_str("Some(())}\n");
}
