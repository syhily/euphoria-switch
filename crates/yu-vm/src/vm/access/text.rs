use crate::vm::Vm;

impl Vm {
    pub(crate) fn text_advance_buttons(&self) -> (bool, bool) {
        (
            self.inputs
                .input
                .text_click_requested(&self.script_text.text.click_buttons),
            self.inputs
                .input
                .text_skip_requested(&self.script_text.text.skip_buttons),
        )
    }

    pub(crate) fn append_text_for_script(&mut self, bytes: &[u8]) {
        self.script_text.text.append_text(bytes);
    }

    pub(crate) fn set_text(&mut self, bytes: Vec<u8>) {
        self.script_text.text.bytes = bytes;
    }

    pub(crate) fn set_text_flags(&mut self, bytes: Vec<u8>) {
        self.script_text.text.flags = bytes;
    }
}
