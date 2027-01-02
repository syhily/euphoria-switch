use yu_model::tables::ScriptFile;
use yu_model::tables::WindowRec;
use yu_model::value::VarSpace;

use crate::vm::Vm;
use crate::vm::plan::CallArgExpr;
use crate::vm::plan::CgArg;
use crate::vm::plan::Plan;
use crate::vm::plan::ScriptBuilder;
use crate::vm::plan::compile::CgActPlan;

impl Vm {
    pub(crate) fn compile_cg(
        &self,
        opcode: u8,
        windows: &[WindowRec],
        script: &ScriptFile,
        builder: &mut ScriptBuilder,
    ) -> Option<Plan> {
        let decl = self.tables.boot.yscm.command(opcode)?;
        let mark = builder.checkpoint();
        let args_start = u32::try_from(builder.cg_args.len()).ok()?;
        let mut id: Option<(u32, u16)> = None;
        let mut idno = (0u32, 0u16);
        let mut file_slot = u8::MAX;
        for w in windows {
            if w.length == 0 {
                continue;
            }
            let name = decl
                .params
                .get(usize::from(w.kind))
                .map(|p| p.name.as_str())
                .filter(|n| !n.is_empty())?;
            let comp = (w.slot >> 8) as u32;
            if comp > 2 {
                builder.rollback(mark);
                return None;
            }
            let instrs = self.decode_window_strict(script.window_payload(w))?;
            match name {
                "ID" => {
                    let (start, len) = self.compile_str_expr_checked(&instrs, builder)?;
                    id = Some((start, u16::from(len)));
                }
                "IDNO" => idno = self.materialize_expr(self.compile_expr_instrs(&instrs, builder)?, builder)?,
                _ => {
                    if name == "FILE" {
                        file_slot = w.kind;
                    }
                    let int_mark = builder.checkpoint();
                    let expr = match self.compile_expr_instrs(&instrs, builder) {
                        Some(e) => CallArgExpr::Int(e),
                        None => {
                            builder.rollback(int_mark);
                            if let Some(bytes) = self.decode_str_literal(&instrs) {
                                CallArgExpr::StrLit(builder.add_str(&bytes)?)
                            } else if let Some(var) = yu_model::expr::single_value_var(&instrs) {
                                if var.space == VarSpace::Dollar && var.id >= self.env.sys_count {
                                    CallArgExpr::StrVar(var)
                                } else {
                                    builder.rollback(mark);
                                    return None;
                                }
                            } else {
                                let (start, len) = self.compile_str_expr_checked(&instrs, builder)?;
                                CallArgExpr::StrParts { start, len }
                            }
                        }
                    };
                    builder.cg_args.push(CgArg {
                        slot: w.kind,
                        comp: comp as u8,
                        expr,
                    });
                }
            }
        }
        let len = builder.cg_args.len() - args_start as usize;
        let Some(args_len) = u8::try_from(len).ok() else {
            builder.rollback(mark);
            return None;
        };
        let (id_start, id_len) = id?;
        Some(Plan::Cg {
            id_start,
            id_len,
            idno_start: idno.0,
            idno_len: idno.1,
            args_start,
            args_len,
            file_slot,
        })
    }

    pub(crate) fn compile_cgact(
        &self,
        opcode: u8,
        windows: &[WindowRec],
        script: &ScriptFile,
        builder: &mut ScriptBuilder,
    ) -> Option<Plan> {
        let decl = self.tables.boot.yscm.command(opcode)?;
        let mark = builder.checkpoint();
        let args_mark = builder.cg_args.len();
        let result = (|| {
            let args_start = u32::try_from(builder.cg_args.len()).ok()?;
            let mut id_starts = [0u32; 4];
            let mut id_lens = [0u16; 4];
            let mut id_slots = [0u8; 4];
            let mut idno_starts = [0u32; 4];
            let mut idno_lens = [0u16; 4];
            let mut idno_slots = [0u8; 4];
            for w in windows {
                if w.length == 0 {
                    continue;
                }
                let name = decl
                    .params
                    .get(usize::from(w.kind))
                    .map(|p| p.name.as_str())
                    .filter(|n| !n.is_empty())?;
                let comp = (w.slot >> 8) as u32;
                if comp > 2 {
                    return None;
                }
                let instrs = self.decode_window_strict(script.window_payload(w))?;
                let id_index = match name {
                    "ID" => Some(0),
                    "ID2" => Some(1),
                    "ID3" => Some(2),
                    "ID4" => Some(3),
                    _ => None,
                };
                if let Some(index) = id_index {
                    if id_lens[index] != 0 {
                        return None;
                    }
                    let (start, len) = self.compile_str_expr_checked(&instrs, builder)?;
                    id_starts[index] = start;
                    id_lens[index] = u16::from(len);
                    id_slots[index] = w.kind;
                    continue;
                }
                let idno_index = match name {
                    "IDNO" => Some(0),
                    "IDNO2" => Some(1),
                    "IDNO3" => Some(2),
                    "IDNO4" => Some(3),
                    _ => None,
                };
                if let Some(index) = idno_index {
                    if idno_lens[index] != 0 {
                        return None;
                    }
                    let (start, len) = self.materialize_expr(self.compile_expr_instrs(&instrs, builder)?, builder)?;
                    idno_starts[index] = start;
                    idno_lens[index] = len;
                    idno_slots[index] = w.kind;
                    continue;
                }
                let int_mark = builder.checkpoint();
                let expr = match self.compile_expr_instrs(&instrs, builder) {
                    Some(e) => CallArgExpr::Int(e),
                    None => {
                        builder.rollback(int_mark);
                        if let Some(bytes) = self.decode_str_literal(&instrs) {
                            CallArgExpr::StrLit(builder.add_str(&bytes)?)
                        } else if let Some(var) = yu_model::expr::single_value_var(&instrs) {
                            if var.space == VarSpace::Dollar && var.id >= self.env.sys_count {
                                CallArgExpr::StrVar(var)
                            } else {
                                return None;
                            }
                        } else {
                            let (start, len) = self.compile_str_expr_checked(&instrs, builder)?;
                            CallArgExpr::StrParts { start, len }
                        }
                    }
                };
                builder.cg_args.push(CgArg {
                    slot: w.kind,
                    comp: comp as u8,
                    expr,
                });
            }
            if id_lens[0] == 0 {
                return None;
            }
            let args_len = u8::try_from(builder.cg_args.len() - args_start as usize).ok()?;
            let index = u32::try_from(builder.cgacts.len()).ok()?;
            builder.cgacts.push(CgActPlan {
                id_starts,
                id_lens,
                id_slots,
                idno_starts,
                idno_lens,
                idno_slots,
                args_start,
                args_len,
            });
            Some(Plan::CgAct(index))
        })();
        if result.is_none() {
            builder.rollback(mark);
            builder.cg_args.truncate(args_mark);
        }
        result
    }
}
