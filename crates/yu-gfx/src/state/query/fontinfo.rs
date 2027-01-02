use std::collections::BTreeMap;

use yu_diag::Diag;
use yu_model::event::ArgValue;
use yu_model::value::Value;

use crate::error;
use crate::state::GfxState;
use crate::state::dispatch::arg_type_diag;
use crate::state::query::int_arg;
use crate::state::query::single_flag;

impl GfxState {
    pub(crate) fn query_fontinfo(&self, args: &[ArgValue]) -> Result<Value, Diag> {
        let resolved = self.script.params.resolve("FONTINFO", args);
        let mut flags: BTreeMap<&str, i64> = BTreeMap::new();
        let mut no: Option<i64> = None;
        for r in resolved {
            match r.name {
                Some("LET") => {}
                Some("NO") => no = int_arg(r.value),
                Some(name) => {
                    let Some(v) = int_arg(r.value) else {
                        return Err(arg_type_diag("FONTINFO", name, "integer"));
                    };
                    if v != 0 {
                        flags.insert(name, v);
                    }
                }
                None => {
                    return Err(error::unimplemented(
                        error::code::ARG_MISSING,
                        format!("FONTINFO slot {} is not in the ysc argument table", r.slot),
                    ));
                }
            }
        }
        let Some((flag, _)) = single_flag(&flags, "FONTINFO")? else {
            return Err(error::unimplemented(
                error::code::INFO_MULTI,
                "FONTINFO given no query field",
            ));
        };
        Ok(match flag {
            "COLOR" => Value::Int(i64::from(self.text.style.color)),

            "COLOR2" => Value::Int(self.text.style.color2.map_or(-1, i64::from)),
            "SX" => Value::Int(self.text.style.size_x),
            "SY" => Value::Int(self.text.style.size_y),

            "BOLD" => Value::Int(i64::from(self.text.style.bold)),
            "ANTIALIASING" => Value::Int(i64::from(self.text.style.antialias)),
            "DRAWMODE" => Value::Int(self.text.style.draw_mode),

            "GRADATION" => Value::Int(self.text.style.gradation),
            "ROTATION" => Value::Int(self.text.style.rotation),
            "NAME" => {
                if let Some(n) = no {
                    let idx = if n >= 1 { (n - 1) as usize } else { usize::MAX };

                    return Ok(Value::Str(
                        self.text.font_families.get(idx).cloned().unwrap_or_default(),
                    ));
                }
                match &self.text.style.name {
                    Some(n) if !n.is_empty() && !self.text.font_engine_families.iter().any(|f| f == n) => {
                        Value::Str(n.clone())
                    }

                    other => match &self.text.font_default_name {
                        Some(name) => Value::Str(name.clone()),
                        None => match other {
                            Some(n) => Value::Str(n.clone()),
                            None => {
                                return Err(error::unimplemented(
                                    error::code::INFO_UNSUPPORTED,
                                    "FONTINFO[NAME] no font name set; the system default name is not evidenced",
                                ));
                            }
                        },
                    },
                }
            }

            "NUM" => Value::Int(self.text.font_families.len() as i64),
            "LANG" => {
                let _ = no;
                Value::Int(0)
            }

            "PITCH" => Value::Int(0),
            other => {
                return Err(error::unimplemented(
                    error::code::INFO_UNSUPPORTED,
                    format!("FONTINFO[{other}] semantics not evidenced"),
                ));
            }
        })
    }
}
