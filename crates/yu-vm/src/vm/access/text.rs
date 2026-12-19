use std::collections::BTreeMap;

use crate::vm::Vm;
impl Vm {
    pub fn texts(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.texts
    }

    pub fn current_text(&self) -> Vec<u8> {
        self.text.bytes.clone()
    }

    pub fn text_flags(&self) -> Vec<u8> {
        self.text.flags.clone()
    }

    pub fn text_bytes(&self) -> &[u8] {
        &self.text.bytes
    }

    pub fn text_flags_ref(&self) -> &[u8] {
        &self.text.flags
    }

    pub fn text_output_mode(&self) -> u8 {
        self.text.output_mode
    }

    pub(crate) fn text_window_none(&self) -> bool {
        self.text.window().is_none()
    }

    pub(crate) fn text_line_complete_now(&self) -> bool {
        self.text.line_complete()
    }

    pub fn text_state(&self) -> crate::text::TextSnapshot {
        crate::text::TextSnapshot::from(&self.text)
    }

    pub fn text_frame(&self, since: usize) -> crate::text::TextFrame {
        self.text.text_frame(since)
    }

    pub fn text_steps_len(&self) -> usize {
        self.text.steps_len()
    }

    pub fn text_page_clear_seq(&self) -> u64 {
        self.text.page_clear_seq
    }

    pub(crate) fn text_advance_buttons(&self) -> (bool, bool) {
        (
            self.input.text_click_requested(&self.text.click_buttons),
            self.input.text_skip_requested(&self.text.skip_buttons),
        )
    }

    pub fn text_layer_id(&self) -> &[u8] {
        &self.text.layer_id
    }

    pub fn set_text_layer_probe(&mut self, probe: Option<Box<dyn FnMut(&[u8]) -> Option<(i64, i64)>>>) {
        self.text_layer_probe = probe;
    }

    #[must_use]
    pub fn translation_stats(&self) -> Option<crate::translation::TranslationStats> {
        self.translation
            .as_ref()
            .map(crate::translation::TranslationTable::stats)
    }

    #[must_use]
    pub fn translation_counts(&self) -> Option<(usize, usize, usize)> {
        self.translation
            .as_ref()
            .map(|table| (table.word_count(), table.scenario_count(), table.call_count()))
    }

    pub fn set_text_window(&mut self, size: Option<(i64, i64)>) {
        self.text.set_window(size);
    }

    pub fn set_text_click(&mut self, click: bool) {
        self.text.click = click;
    }

    pub(crate) fn append_text_for_script(&mut self, script_id: u32, bytes: &[u8]) -> yu_format::Codec {
        let _ = script_id;
        let codec = self.display.codec();
        self.text.append_text_with_codec(codec, bytes);
        codec
    }

    pub(crate) fn script_text_codec(&self, _script_id: u32) -> yu_format::Codec {
        self.script_codec
    }

    pub(crate) fn name_text_codec(&self) -> yu_format::Codec {
        self.name_codec
    }

    pub(crate) fn set_text(&mut self, bytes: Vec<u8>) {
        self.text.bytes = bytes;
    }

    pub(crate) fn clear_text(&mut self) {
        self.text.clear();
    }

    pub(crate) fn set_text_flags(&mut self, bytes: Vec<u8>) {
        self.text.flags = bytes;
    }
}
