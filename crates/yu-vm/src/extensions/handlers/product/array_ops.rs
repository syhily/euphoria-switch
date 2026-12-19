use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::value::ElemType;
use yu_model::value::Value;

use crate::Vm;
use crate::VmError;
use crate::task::StepOutcome;
use crate::vm::ExecState;

impl Vm {
    pub(super) fn product_com_array(
        &mut self,
        st: &ExecState,
        com: i64,
        target: Option<yu_model::expr::LValue>,
    ) -> Result<StepOutcome, VmError> {
        match com {
            1..=3 => {
                {
                    let Some(target) = target else {
                        self.report(diag::recoverable(
                            code::rt::CMD_SLOT,
                            Boundary::Script,
                            format!("PRODUCT[COM={com}] needs a LET array-element target"),
                        ));
                        return Ok(StepOutcome::Continue);
                    };
                    if com == 2 {
                        self.report_unimplemented_variant(
                            "PRODUCT",
                            "COM=2",
                            "PRODUCT[COM=2] takes the official error-message branch (message text not evidenced)",
                        );
                        return Ok(StepOutcome::Continue);
                    }
                    let value = match self.var_shape(target.var) {
                        Some((ElemType::Int, _)) => Value::Int(if com == 1 { 0x1f6 } else { 0 }),
                        Some((ElemType::Float, _)) => Value::Float(if com == 1 { 502.0 } else { 0.0 }),
                        Some((ElemType::Str, _)) => {
                            self.report(diag::recoverable(
                                code::rt::VAR_TYPE,
                                Boundary::Script,
                                "PRODUCT[COM=1/3] target is not a numeric array element (official errors 0x18b14)",
                            ));
                            return Ok(StepOutcome::Continue);
                        }
                        None => {
                            self.report(diag::recoverable(
                                code::rt::CMD_SLOT,
                                Boundary::Script,
                                format!("PRODUCT[COM={com}] LET target not declared"),
                            ));
                            return Ok(StepOutcome::Continue);
                        }
                    };
                    self.write_target(st, &target, &value)?;
                }
                Ok(StepOutcome::Continue)
            }
            29 => {
                {
                    if let Some(target) = target {
                        self.write_target(st, &target, &Value::Int(0))?;
                    }
                }
                Ok(StepOutcome::Continue)
            }
            _ => Ok(StepOutcome::Continue),
        }
    }
}
