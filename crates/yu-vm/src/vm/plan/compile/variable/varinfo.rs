use crate::Value;
use crate::semantics::SjisCodeMode;
use crate::tables::ScriptFile;
use crate::tables::WindowRec;
use crate::value::VarRef;
use crate::value::VarSpace;
use crate::vm::Vm;
use crate::vm::plan::Plan;
use crate::vm::plan::ScriptBuilder;
use crate::vm::plan::VarInfoKind;
use crate::vm::plan::VarInfoPlan;

impl Vm {
    pub(crate) fn compile_varinfo(
        &self,
        opcode: u8,
        windows: &[WindowRec],
        script: &ScriptFile,
        builder: &mut ScriptBuilder,
    ) -> Option<Plan> {
        let decl = self.tables.boot.yscm.command(opcode)?;
        let sjis_inert = self.semantics.varinfo_sjis == SjisCodeMode::Inert;
        let utf8_active = self.script_codec == yu_format::Codec::Utf8;

        let mut set: Option<VarRef> = None;
        let mut target: Option<VarRef> = None;
        let mut query: Option<&str> = None;
        let mut int_win: Option<&WindowRec> = None;
        let mut str_win: Option<&WindowRec> = None;
        let mut no_win: Option<&WindowRec> = None;

        for w in windows {
            if w.length == 0 {
                continue;
            }
            match w.kind {
                0 => {
                    let instrs = self.decode_window_strict(script.window_payload(w))?;
                    let var = crate::expr::single_var(&instrs)?;
                    if !self.plain_var(var) {
                        return None;
                    }
                    set = Some(var);
                }
                1 => {
                    let instrs = self.decode_window_strict(script.window_payload(w))?;
                    let var = crate::expr::single_var(&instrs)?;
                    if var.space != VarSpace::At || var.id < self.sys_count {
                        return None;
                    }
                    target = Some(var);
                }
                slot => {
                    let name = decl.params.get(usize::from(slot)).map(|p| p.name.as_str())?;
                    match name {
                        "INT" => int_win = Some(w),
                        "STR" => str_win = Some(w),
                        "NO" => no_win = Some(w),
                        "FLT" | "NO2" => return None,
                        _ => {
                            let is_helper = (name == "UTF8CODE" && !utf8_active) || (sjis_inert && name == "SJISCODE");
                            let instrs = self.decode_window_strict(script.window_payload(w))?;
                            let Value::Int(n) = crate::expr::const_value_instrs(&instrs)? else {
                                return None;
                            };
                            if is_helper {
                                if n != 0 {
                                    return None;
                                }
                            } else if query.is_none() && n != 0 {
                                query = Some(name);
                            }
                        }
                    }
                }
            }
        }

        let set = set?;
        let query = query?;
        let mark = builder.checkpoint();
        let kind = match query {
            "TYPE" => VarInfoKind::Type,
            "DIMNUM" => VarInfoKind::DimNum,
            name if name.starts_with("DIMSIZE") => {
                let k = match name.strip_prefix("DIMSIZE") {
                    None | Some("") => 1usize,
                    Some(digits) => digits.parse::<usize>().ok()?,
                };
                let dim = u8::try_from(k.checked_sub(1)?).ok()?;
                VarInfoKind::DimSize(dim)
            }
            "LENGTH" if set.space == VarSpace::Dollar => VarInfoKind::Length,
            "STRTYPE" if set.space == VarSpace::Dollar => VarInfoKind::StrType,
            "SEARCH" => {
                let start = match no_win {
                    None => None,
                    Some(w) => match self.compile_expr_payload(script.window_payload(w), builder) {
                        Some(expr) => Some(expr),
                        None => {
                            builder.rollback(mark);
                            return None;
                        }
                    },
                };
                if set.space == VarSpace::At {
                    let w = int_win?;
                    let needle = match self.compile_expr_payload(script.window_payload(w), builder) {
                        Some(expr) => expr,
                        None => {
                            builder.rollback(mark);
                            return None;
                        }
                    };
                    VarInfoKind::SearchInt { needle, start }
                } else if set.space == VarSpace::Dollar {
                    let w = str_win?;
                    let instrs = match self.decode_window_strict(script.window_payload(w)) {
                        Some(list) => list,
                        None => {
                            builder.rollback(mark);
                            return None;
                        }
                    };
                    if let Some(bytes) = self.decode_str_literal(&instrs) {
                        let Some(span) = builder.add_str(&bytes) else {
                            builder.rollback(mark);
                            return None;
                        };
                        VarInfoKind::SearchStrLit { span, start }
                    } else if let Some((parts_start, parts_len)) = self.compile_str_expr_checked(&instrs, builder) {
                        VarInfoKind::SearchStrParts {
                            parts_start,
                            parts_len,
                            start,
                        }
                    } else {
                        builder.rollback(mark);
                        return None;
                    }
                } else {
                    builder.rollback(mark);
                    return None;
                }
            }
            _ => {
                builder.rollback(mark);
                return None;
            }
        };

        let idx = u32::try_from(builder.varinfos.len()).ok()?;
        builder.varinfos.push(VarInfoPlan { set, target, kind });
        Some(Plan::VarInfo(idx))
    }
}
