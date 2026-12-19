use yu_diag::Boundary;

use crate::Value;
use crate::Vm;
use crate::VmError;
use crate::code;
use crate::diag;
use crate::task::StepOutcome;
use crate::vm::ExecState;
impl Vm {
    pub(super) fn product_com_scenario_lex(
        &mut self,
        st: &mut ExecState,
        com: i64,
        target: Option<crate::expr::LValue>,
        pstr: Option<Vec<u8>>,
        pints: [Option<i64>; 3],
    ) -> Result<StepOutcome, VmError> {
        match com {
            22 => {
                {
                    if let Some(line) = pstr.as_deref() {
                        let preview = &line[..line.len().min(96)];
                        self.report(diag::verbose(
                            code::rt::PRODUCT_TRACE,
                            Boundary::Script,
                            format!("PRODUCT[COM=22] line={:?}", String::from_utf8_lossy(preview)),
                        ));
                    }
                    let codec = self.script_text_codec(st.script_id);
                    let mut lex = self.extensions.as_ref().map(|s| s.scenario_lex).unwrap_or_default();
                    let tokens = pstr
                        .as_deref()
                        .map(|line| crate::extensions::scenario::tokenize_stateful(line, codec, &mut lex))
                        .unwrap_or_default();
                    if let Some(state) = self.extensions.as_mut() {
                        state.scenario_lex = lex;
                    }
                    if pstr
                        .as_deref()
                        .is_some_and(|line| line.windows(8).any(|w| w == b"03_01_22"))
                    {
                        let dump: Vec<String> = tokens
                            .iter()
                            .map(|t| format!("{:#04x}:{}", t.code, String::from_utf8_lossy(&t.text)))
                            .collect();
                        self.report(diag::verbose(
                            code::rt::PRODUCT_TRACE,
                            Boundary::Script,
                            format!("PRODUCT[COM=22] tokens={}", dump.join(" | ")),
                        ));
                    }
                    let arrays =
                        self.scenario_token_vars(pints[0].unwrap_or(0), pints[1].unwrap_or(0), pints[2].unwrap_or(0));
                    if let Some((str_var, int_var)) = arrays {
                        self.report(diag::verbose(
                            code::rt::PRODUCT_TRACE,
                            Boundary::Script,
                            format!(
                                "PRODUCT[COM=22] outputs {} {:?} / {} {:?}",
                                str_var.display(),
                                self.var_shape(str_var).map(|(_, d)| d),
                                int_var.display(),
                                self.var_shape(int_var).map(|(_, d)| d)
                            ),
                        ));
                        let offset = 0usize;
                        let sdim = self
                            .var_shape(str_var)
                            .and_then(|(_, d)| d.first().copied())
                            .unwrap_or(0);
                        let idim = self
                            .var_shape(int_var)
                            .and_then(|(_, d)| d.first().copied())
                            .unwrap_or(0);
                        if tokens.len() > sdim || tokens.len() > idim {
                            self.report(diag::recoverable(
                                code::rt::VAR_SHAPE,
                                Boundary::Script,
                                format!(
                                    "PRODUCT[COM=22] token count {} exceeds the output array's dimension \
            STR={sdim} INT={idim}; the official writer reports out-of-bounds error 0x18b14",
                                    tokens.len()
                                ),
                            ));
                        }
                        for (i, tok) in tokens.iter().enumerate() {
                            if offset + i < sdim {
                                if let Err(d) = self.store_mut().write(
                                    str_var,
                                    &[(offset + i) as i64],
                                    &Value::Str(tok.text.clone()),
                                ) {
                                    self.report(d);
                                    break;
                                }
                            }
                            if i < idim {
                                if let Err(d) = self.store_mut().write(int_var, &[i as i64], &Value::Int(tok.code)) {
                                    self.report(d);
                                    break;
                                }
                            }
                        }
                    } else {
                        self.report_unimplemented_variant(
                            "PRODUCT",
                            "COM=22/vars",
                            "PRODUCT[COM=22] did not locate the token output array\
            (PINT2/PINT3 were not written back and ysv has no unique STR[1024]+INT[1024] pair);\
            text/type codes not written; returning token count only",
                        );
                    }
                    if let Some(target) = target {
                        self.write_target(st, &target, &Value::Int(tokens.len() as i64))?;
                    }
                }
                Ok(StepOutcome::Continue)
            }
            _ => Ok(StepOutcome::Continue),
        }
    }
}
