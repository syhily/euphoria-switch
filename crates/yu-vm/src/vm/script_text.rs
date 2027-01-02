use std::collections::BTreeMap;

use yu_format::text::TunnelTable;
use yu_format::translation::TranslationTable;

use crate::vm::state::TextLayerProbe;

pub struct ScriptText {
    pub(crate) text_total: i64,

    pub(crate) texts: BTreeMap<String, Vec<u8>>,

    pub(crate) text: yu_model::text::TextState,

    pub(crate) text_layer_probe: Option<TextLayerProbe>,

    pub(crate) tunnel: Option<TunnelTable>,

    pub(crate) translation: Option<TranslationTable>,

    pub(crate) vertical_output_site: Option<(u32, u32)>,

    pub(crate) vertical_text_active: Option<bool>,
}

impl ScriptText {
    pub fn text_total(&self) -> i64 {
        self.text_total
    }
    pub(crate) fn enters_vertical_output(&self, script_id: u32, pc: u32) -> bool {
        self.vertical_output_site == Some((script_id, pc))
    }
    pub fn text_tunnel(&self) -> Option<&yu_format::text::TunnelTable> {
        self.tunnel.as_ref()
    }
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
    pub fn text_output_mode(&self) -> u8 {
        self.text.output_mode
    }
    pub fn text_state(&self) -> yu_model::text::TextSnapshot {
        yu_model::text::TextSnapshot::from(&self.text)
    }
    pub fn text_frame(&self, since: usize) -> yu_model::text::TextFrame {
        self.text.text_frame(since)
    }
    pub fn text_page_clear_seq(&self) -> u64 {
        self.text.page_clear_seq
    }
    pub fn text_layer_id(&self) -> &[u8] {
        &self.text.layer_id
    }
    pub fn set_text_layer_probe(&mut self, probe: Option<crate::vm::state::TextLayerProbe>) {
        self.text_layer_probe = probe;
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
}
