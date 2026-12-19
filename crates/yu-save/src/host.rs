use std::sync::Arc;
use std::sync::Mutex;

use yu_diag::Diag;
use yu_model::event::VarSnapshot;
use yu_model::event::VmEvent;
use yu_model::tables::YscmTable;
use yu_model::value::VarRef;

use crate::state::SaveState;

#[derive(Clone)]
pub struct SaveHost {
    state: Arc<Mutex<SaveState>>,
    yscm: Arc<YscmTable>,
}

impl SaveHost {
    pub fn new(state: Arc<Mutex<SaveState>>, yscm: YscmTable) -> Self {
        Self {
            state,
            yscm: Arc::new(yscm),
        }
    }

    pub fn state(&self) -> Arc<Mutex<SaveState>> {
        Arc::clone(&self.state)
    }

    pub fn apply_event(&self, ev: &VmEvent) {
        let mut state = self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        state.apply_event(ev, &self.yscm);
    }

    pub fn apply_events<'a>(&self, events: impl IntoIterator<Item = &'a VmEvent>) {
        for ev in events {
            self.apply_event(ev);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, SaveState> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl yu_model::event::SaveHost for SaveHost {
    fn apply_event(&mut self, ev: &VmEvent) {
        SaveHost::apply_event(self, ev);
    }

    fn reserve(&mut self, dno: u32, var: VarRef, snap: &VarSnapshot) -> Result<(), Diag> {
        self.lock().reserve(dno, var, snap)
    }

    fn flush(&mut self, file: &str) -> Result<(), Diag> {
        self.lock().flush(file)
    }

    fn save_end(&mut self) {
        self.lock().save_end();
    }

    fn load_var(&mut self, file: &str, dno: u32) -> Result<VarSnapshot, Diag> {
        self.lock().load_var(file, dno)
    }

    fn reserve_image(&mut self, dno: u32, image: &yu_model::event::CapturedImage) -> Result<(), Diag> {
        self.lock().reserve_image(dno, image)
    }

    fn load_image(&mut self, file: &str, dno: u32) -> Result<yu_model::event::CapturedImage, Diag> {
        self.lock().load_image(file, dno)
    }
}
