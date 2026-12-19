use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::value::ElemType;
use yu_model::value::Value;
use yu_model::value::VarRef;

use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;
use crate::vm::handlers::char_ops::str_char_count;

pub(super) struct VarInfoQueryContext<'a> {
    pub shape: (ElemType, &'a [usize]),
    pub varinfo_names: &'a [String],
    pub flags: &'a [(u8, i64)],
}

impl Vm {
    pub(super) fn compute_varinfo_query(
        &mut self,
        st: &ExecState,
        set: &yu_model::expr::LValue,
        cmd: &Cmd,
        slot: u8,
        ctx: &VarInfoQueryContext<'_>,
        query: Option<&str>,
    ) -> Result<Option<Value>, VmError> {
        let VarInfoQueryContext {
            shape,
            varinfo_names,
            flags,
        } = *ctx;
        let set_var = set.var;
        match query {
            Some("TYPE") => Ok(Some(Value::Int(match shape.0 {
                ElemType::Int => 1,
                ElemType::Float => 2,
                ElemType::Str => 3,
            }))),
            Some("DIMNUM") => Ok(Some(Value::Int(shape.1.len() as i64))),
            Some(name) if name.starts_with("DIMSIZE") => Ok(Some({
                let k = match name.strip_prefix("DIMSIZE") {
                    None | Some("") => 1,
                    Some(digits) => digits.parse::<usize>().map_err(|_| {
                        diag::fatal(
                            code::rt::CMD_SLOT,
                            Boundary::Script,
                            format!("VARINFO: the dimension ordinal of argument `{name}` is unparseable"),
                        )
                    })?,
                };
                match shape.1.get(k - 1) {
                    Some(&d) => Value::Int(d as i64),
                    None => {
                        return Err(diag::fatal(
                            code::rt::VAR_SHAPE,
                            Boundary::Script,
                            format!("VARINFO {name} exceeds the dimension count {}", shape.1.len()),
                        )
                        .into());
                    }
                }
            })),
            Some("LENGTH") => Ok(Some({
                let codec = self.script_text_codec(st.script_id);
                let bytes = self.read_string_var(st, set_var, &set.indices, "LENGTH")?;
                Value::Int(str_char_count(codec, &bytes) as i64)
            })),
            Some("STRTYPE") => {
                Ok(Some({
                    let bytes = self.read_string_var(st, set_var, &set.indices, "STRTYPE")?;
                    let Some(&first) = bytes.first() else {
                        return Err (diag :: fatal (code :: rt :: VAR_TYPE , Boundary :: Script , "VARINFO STRTYPE: the string is empty (the official handler errors when the first byte is 0 \
            0x18c4a and returns -1; REA 0x45674e)" ,) . into ()) ;
                    };
                    Value::Int(if self.script_text_codec(st.script_id).is_lead(first) {
                        2
                    } else {
                        1
                    })
                }))
            }
            Some("SEARCH") => Ok(Some({
                let need = array_needle(varinfo_names, self, cmd, st, set_var)?;
                let (ty, dims) = shape;
                let (ty, dims) = (ty, dims.to_vec());
                if dims.len() != 1 {
                    return Err(diag::fatal(
                        code::rt::VAR_SHAPE,
                        Boundary::Script,
                        format!(
                            "VARINFO SEARCH supports one-dimensional arrays only; target has {} dimensions",
                            dims.len()
                        ),
                    )
                    .into());
                }
                let no_slot = varinfo_no_slot(varinfo_names);
                let start = no_slot.and_then(|s| flags_get(flags, s)).unwrap_or(0).max(0);
                let found = match &need {
                    Some(want) => self
                        .store
                        .search_1d(set_var, start as usize, want, ty)
                        .map(|index| index as i64)
                        .unwrap_or(-1),
                    None => -1,
                };
                Value::Int(found)
            })),
            other => Err(diag::unimplemented(
                code::rt::CMD_UNIMPLEMENTED,
                Boundary::Script,
                format!(
                    "VARINFO argument `{}` (slot {slot}) is not implemented (no manual page / no REA evidence)",
                    other.unwrap_or("<not in the project ysc table>")
                ),
            )
            .into()),
        }
    }
}

fn array_needle(
    varinfo_names: &[String],
    vm: &mut Vm,
    cmd: &Cmd,
    st: &ExecState,
    set: VarRef,
) -> Result<Option<Value>, VmError> {
    let ty = vm.store.shape(set).map(|s| s.0);
    let want = match ty {
        Some(ElemType::Str) => "STR",
        Some(ElemType::Float) => "FLT",
        Some(ElemType::Int) => "INT",
        None => return Ok(None),
    };
    let Some(slot) = varinfo_names.iter().position(|n| n == want).map(|i| i as u8) else {
        return Ok(None);
    };
    for w in &cmd.windows {
        if w.rec.length == 0 || w.rec.kind != slot {
            continue;
        }
        return Ok(Some(vm.eval_window(st, w)?));
    }
    let _ = cmd;
    Ok(None)
}

fn flags_get(flags: &[(u8, i64)], slot: u8) -> Option<i64> {
    flags.iter().find(|(s, _)| *s == slot).map(|(_, v)| *v)
}

fn varinfo_slot(varinfo_names: &[String], name: &str) -> Option<u8> {
    varinfo_names.iter().position(|n| n == name).map(|i| i as u8)
}

fn varinfo_no_slot(varinfo_names: &[String]) -> Option<u8> {
    varinfo_slot(varinfo_names, "NO")
}
