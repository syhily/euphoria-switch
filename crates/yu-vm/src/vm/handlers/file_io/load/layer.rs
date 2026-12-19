use yu_diag::Boundary;

use crate::code;
use crate::diag;
use crate::task::StepOutcome;
use crate::vm::Vm;
use crate::vm::VmError;

impl Vm {
    pub(crate) fn op_load_layer(
        &mut self,
        file: Option<&str>,
        mem: Option<i64>,
        dno: Option<i64>,
        layer_id_bytes: Option<&[u8]>,
        layer_idno: Option<i64>,
    ) -> Result<StepOutcome, VmError> {
        let composed = layer_id_bytes
            .as_deref()
            .map(|id| Self::compose_layer_id(id, layer_idno));

        if mem.is_none() && (file.is_none() || dno.is_none() || composed.is_none()) {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "LOAD[ID] missing FILE/DNO/ID",
            ));
            return Ok(StepOutcome::Continue);
        }
        let (Some(dno), Some(id)) = (dno, composed.as_deref()) else {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "LOAD[ID] missing DNO/ID",
            ));
            return Ok(StepOutcome::Continue);
        };

        let dno_min = if mem.is_some() { 0 } else { 1 };
        let dno_max = i64::from(self.save_host.as_ref().map_or(1024, |h| h.dno_limit()));
        if !(dno_min..=dno_max).contains(&dno) {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                format!("LOAD DNO={dno} out of range ({dno_min}..={dno_max})"),
            ));
            return Ok(StepOutcome::Continue);
        }

        let mem_slot = match mem {
            Some(slot) if (0..=i64::from(u32::MAX)).contains(&slot) => Some(slot as u32),
            Some(slot) => {
                self.report(diag::recoverable(
                    code::rt::CMD_SLOT,
                    Boundary::Script,
                    format!("LOAD MEM={slot} is invalid (memory slot numbers must be non-negative 32-bit integers)"),
                ));
                return Ok(StepOutcome::Continue);
            }
            None => None,
        };
        if mem_slot == Some(99_999) {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "LOAD[MEM=99999]: official LOAD has no 99999 branch (only SAVE has 0..499 \
                     packed); refusing to execute instead of guessing",
            ));
            return Ok(StepOutcome::Continue);
        }
        let loaded = match self.save_host.as_mut() {
            Some(host) => match mem_slot {
                Some(slot) => host.load_image_mem(slot, dno as u32),
                None => match file.as_deref() {
                    Some(file) => host.load_image(&Self::ensure_sd_ext(file), dno as u32),
                    None => {
                        self.report(diag::recoverable(
                            code::rt::CMD_SLOT,
                            Boundary::Script,
                            "LOAD[ID] missing FILE/MEM",
                        ));
                        return Ok(StepOutcome::Continue);
                    }
                },
            },
            None => return Ok(StepOutcome::Continue),
        };
        match loaded {
            Ok(image) => {
                let applied = match self.graphics_host.as_mut() {
                    Some(host) => host.restore_layer(id, &image),
                    None => Ok(false),
                };
                match applied {
                    Ok(true) => {}
                    Ok(false) => self.report_unimplemented(
                        "LOAD",
                        "LOAD[ID] layer restore: the graphics host did not accept layer pixels (H-P4-02)",
                    ),
                    Err(d) => self.report(d),
                }
            }
            Err(d) => self.report(d),
        }
        Ok(StepOutcome::Continue)
    }
}
