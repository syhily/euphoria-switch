pub struct Dialogs {
    pub(crate) dialogs: Vec<crate::dialog::DialogRequest>,

    pub(crate) next_dialog_id: u64,

    pub(crate) clipboard: Vec<u8>,
}

impl Dialogs {
    pub(crate) fn dialog_pending(&self, task: &str) -> bool {
        self.dialogs.iter().any(|d| d.task == task)
    }

    pub fn pending_dialogs(&self) -> &[crate::dialog::DialogRequest] {
        &self.dialogs
    }
}
