use yu_diag::Diag;
use yu_model::value::Value;

use crate::error;
use crate::error::code;
use crate::state::DIAG_CAP;
use crate::state::SoundState;

impl SoundState {
    pub fn report_unimplemented(&mut self, command: &str) {
        self.report(error::unimplemented(
            code::COMMAND_UNIMPLEMENTED,
            format!("{command}: sound-domain command not evidenced/implemented (unknown command; the MIDI family/CDDA align with official empty stubs and bypass this path)"),
        ));
    }

    pub fn report_arg_type(&mut self, name: &str, value: &Value) {
        self.report(error::recoverable(
            code::ARG_TYPE,
            format!("SOUND argument {name} type mismatch: {value:?}"),
        ));
    }

    pub fn take_diags(&mut self) -> Vec<Diag> {
        std::mem::take(&mut self.diags)
    }

    pub fn diags(&self) -> &[Diag] {
        &self.diags
    }

    pub(super) fn report(&mut self, d: Diag) {
        if self.diags.len() >= DIAG_CAP {
            let batch = (DIAG_CAP / 4).max(1);
            self.diags.drain(..batch);
            self.diags.push(error::info(
                code::LOG_TRUNCATED,
                format!("sound diagnostics exceed {DIAG_CAP}; dropped the oldest {batch}"),
            ));
        }
        self.diags.push(error::at_command(d, self.frame, "SOUND"));
    }

    pub fn start_debug_capture(&self, samples: usize) {
        if let Ok(mut slot) = self.debug_capture.lock() {
            *slot = Some(Vec::with_capacity(samples.min(1 << 22)));

            self.capture_active.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    #[must_use]
    pub fn take_debug_capture(&self) -> Option<Vec<f32>> {
        let taken = match self.debug_capture.lock() {
            Ok(mut slot) => slot.take(),
            Err(_) => None,
        };

        self.capture_active.store(false, std::sync::atomic::Ordering::Relaxed);
        taken
    }

    pub fn clipped_samples(&self) -> u64 {
        self.clipped_samples.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn rt_silence_samples(&self) -> u64 {
        self.rt_silence_samples.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn rt_miss_samples(&self) -> u64 {
        self.rt_miss_samples.load(std::sync::atomic::Ordering::Relaxed)
    }
}
