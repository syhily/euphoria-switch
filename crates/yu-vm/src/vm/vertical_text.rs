use crate::vm::ExecState;
use crate::vm::Vm;

pub(crate) const VERTICAL_OUTPUT_LABEL: &[u8] = b"es.TX.OUTPUT.ONE.W";

pub(crate) fn resolve_vertical_output_site(mut resolve: impl FnMut(&[u8]) -> Option<(u32, u32)>) -> Option<(u32, u32)> {
    resolve(VERTICAL_OUTPUT_LABEL)
}

impl Vm {
    pub(crate) fn sync_vertical_text(&mut self, st: &ExecState) {
        let active = st.in_vertical_text();
        if self.script_text.vertical_text_active == Some(active) {
            return;
        }
        self.script_text.vertical_text_active = Some(active);
        if let Some(host) = self.hosts.graphics_host.as_mut() {
            host.set_vertical_text(active);
        }
    }
}

impl ExecState {
    #[must_use]
    pub fn in_vertical_text(&self) -> bool {
        self.frames.iter().any(|frame| frame.vertical_text)
    }
}
