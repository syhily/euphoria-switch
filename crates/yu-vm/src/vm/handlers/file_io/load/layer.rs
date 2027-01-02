use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;

use crate::task::StepOutcome;
use crate::vm::Vm;
use crate::vm::VmError;

impl Vm {
    pub(crate) fn op_load_layer(
        &mut self,
        file: Option<&str>,
        dno: Option<i64>,
        layer_id_bytes: Option<&[u8]>,
    ) -> Result<StepOutcome, VmError> {
        if file.is_none() || dno.is_none() || layer_id_bytes.is_none() {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "LOAD[ID] missing FILE/DNO/ID",
            ));
            return Ok(StepOutcome::Continue);
        }
        let (Some(dno), Some(id)) = (dno, layer_id_bytes) else {
            return Ok(StepOutcome::Continue);
        };
        if !(1..=1024).contains(&dno) {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                format!("LOAD DNO={dno} out of range (1..=1024)"),
            ));
            return Ok(StepOutcome::Continue);
        }

        let loaded = match self.hosts.save_host.as_mut() {
            Some(host) => host.load_image(&Self::ensure_sd_ext(file.unwrap_or_default()), dno as u32),
            None => return Ok(StepOutcome::Continue),
        };
        match loaded {
            Ok(image) => {
                let applied = match self.hosts.graphics_host.as_mut() {
                    Some(host) => host.restore_layer(id, &image),
                    None => Ok(false),
                };
                match applied {
                    Ok(true) => {}
                    Ok(false) => self.report_unimplemented(
                        "LOAD",
                        "LOAD[ID] layer restore: the graphics host did not accept layer pixels",
                    ),
                    Err(d) => self.report(d),
                }
            }
            Err(d) => self.report(d),
        }
        Ok(StepOutcome::Continue)
    }
}
