use std::sync::{Arc, Mutex};

use yu_log::Diag;
use yu_rt::event::{LoadedBlock, VarSnapshot, VmEvent};
use yu_rt::tables::YscmTable;
use yu_rt::value::{ElemType, VarRef};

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
       
       
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.apply_event(ev, &self.yscm);
    }

   
    pub fn apply_events<'a>(&self, events: impl IntoIterator<Item = &'a VmEvent>) {
        for ev in events {
            self.apply_event(ev);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, SaveState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl yu_rt::event::SaveHost for SaveHost {
    fn apply_event(&mut self, ev: &VmEvent) {
        SaveHost::apply_event(self, ev);
    }

    fn reserve(&mut self, dno: u32, var: VarRef, snap: &VarSnapshot) -> Result<(), Diag> {
        self.lock().reserve(dno, var, snap)
    }

    fn reserve_group(
        &mut self,
        dno: u32,
        ty: ElemType,
        group: u8,
        vars: &[(u16, VarSnapshot)],
    ) -> Result<(), Diag> {
        self.lock().reserve_group(dno, ty, group, vars)
    }

    fn flush(&mut self, file: &str) -> Result<(), Diag> {
        self.lock().flush(file)
    }

    fn dno_limit(&self) -> u32 {
        self.lock().dno_limit()
    }

    fn save_end(&mut self) {
        self.lock().save_end();
    }

    fn load_block(&mut self, file: &str, dno: u32) -> Result<LoadedBlock, Diag> {
        self.lock().load_block(file, dno)
    }

    fn load_mem_pack(&mut self, file: &str) -> Result<(), Diag> {
        self.lock().load_mem_pack(file)
    }

    fn save_mem(&mut self, slot: u32) -> Result<(), Diag> {
        self.lock().save_mem(slot)
    }

    fn pack_mem(&mut self) -> Result<(), Diag> {
        self.lock().pack_mem()
    }

    fn load_block_mem(&mut self, slot: u32, dno: u32) -> Result<LoadedBlock, Diag> {
        self.lock().load_block_mem(slot, dno)
    }

    fn load_image_mem(
        &mut self,
        slot: u32,
        dno: u32,
    ) -> Result<yu_rt::event::CapturedImage, Diag> {
        self.lock().load_image_mem(slot, dno)
    }

    fn reserve_image(
        &mut self,
        dno: u32,
        image: &yu_rt::event::CapturedImage,
    ) -> Result<(), Diag> {
        self.lock().reserve_image(dno, image)
    }

    fn load_image(
        &mut self,
        file: &str,
        dno: u32,
    ) -> Result<yu_rt::event::CapturedImage, Diag> {
        self.lock().load_image(file, dno)
    }
}
