use yu_diag::Diag;

use crate::task::Effect;

pub struct Outbox {
    pub(crate) diags: Vec<Diag>,

    pub(crate) pending_effects: Vec<Effect>,
}

impl Outbox {
    pub fn diags(&self) -> &[Diag] {
        &self.diags
    }
    pub fn take_diags(&mut self) -> Vec<Diag> {
        std::mem::take(&mut self.diags)
    }
    pub(crate) fn emit_diag(&mut self, d: Diag) {
        self.diags.push(d);
    }
    pub(crate) fn push_effect(&mut self, e: Effect) {
        self.pending_effects.push(e);
    }
}
