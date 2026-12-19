use yu_model::code;

mod array_ops;
mod file_drop;
mod scenario_lex;
mod text_host;

use yu_diag::Boundary;
use yu_model::diag;
use yu_model::expr::LValue;
use yu_model::value::Value;

use crate::Vm;
use crate::VmError;
use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;

impl Vm {
    pub(crate) fn op_product(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let names: &[String] = &cmd.param_names;
        let mut com: Option<i64> = None;
        let mut target: Option<LValue> = None;

        let mut pstr: Option<Vec<u8>> = None;

        let mut pstr2: Option<Vec<u8>> = None;

        let mut pints: [Option<i64>; 3] = [None; 3];
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let name = names.get(usize::from(w.rec.kind)).map(String::as_str).unwrap_or("");
            match name {
                "LET" => target = Some(self.eval_lvalue_window(st, w)?),
                "COM" => match self.eval_window(st, w) {
                    Ok(v) => com = v.as_int(),
                    Err(d) => self.report(d),
                },
                "PSTR" if pstr.is_none() => match self.eval_window(st, w) {
                    Ok(Value::Str(bytes)) => pstr = Some(bytes),
                    Ok(other) => self.report(diag::recoverable(
                        code::rt::VAR_TYPE,
                        Boundary::Script,
                        format!("PRODUCT[PSTR] needs a string; got {}", other.type_name()),
                    )),
                    Err(d) => self.report(d),
                },
                "PSTR2" if pstr2.is_none() => match self.eval_window(st, w) {
                    Ok(Value::Str(bytes)) => pstr2 = Some(bytes),
                    Ok(other) => self.report(diag::recoverable(
                        code::rt::VAR_TYPE,
                        Boundary::Script,
                        format!("PRODUCT[PSTR2] needs a string; got {}", other.type_name()),
                    )),
                    Err(d) => self.report(d),
                },
                "PINT" | "PINT2" | "PINT3" => {
                    let index = match name {
                        "PINT" => 0,
                        "PINT2" => 1,
                        _ => 2,
                    };
                    match self.eval_window(st, w) {
                        Ok(v) => pints[index] = v.as_int(),
                        Err(d) => self.report(d),
                    }
                }

                _ => {
                    if let Err(d) = self.eval_window(st, w) {
                        self.report(d);
                    }
                }
            }
        }
        let Some(com) = com else {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "PRODUCT missing COM",
            ));
            return Ok(StepOutcome::Continue);
        };

        self.report(diag::verbose(
            code::rt::PRODUCT_TRACE,
            Boundary::Script,
            format!(
                "PRODUCT[COM={com}] PINT={:?} PINT2={:?} PINT3={:?} PSTR={}B",
                pints[0],
                pints[1],
                pints[2],
                pstr.as_deref().map_or(0, <[u8]>::len)
            ),
        ));
        match com {
            1..=3 => self.product_com_array(st, com, target),
            29 => self.product_com_array(st, com, target),
            12 => self.product_com_file_drop(com, pstr, pstr2),
            21 | 24 => self.product_com_file_drop(com, pstr, pstr2),
            22 => self.product_com_scenario_lex(st, com, target, pstr, pints),
            23 => self.product_com_text_host(st, com, target, pints),
            34 => self.product_com_text_host(st, com, target, pints),
            51 | 52 => self.product_com_text_host(st, com, target, pints),
            80 | 81 => self.product_com_text_host(st, com, target, pints),
            100 | 110 => self.product_com_text_host(st, com, target, pints),
            120 => self.product_com_text_host(st, com, target, pints),
            26 | 33 | 36 | 37 | 38 | 10_201 | 10_205 | 21_000 | 21_031 | 0x2776..=0x2779 => {
                self.product_com_text_host(st, com, target, pints)
            }
            90 | 1001 | 20_011..=20_014 => self.product_com_text_host(st, com, target, pints),
            _ => self.product_com_text_host(st, com, target, pints),
        }
    }
}
