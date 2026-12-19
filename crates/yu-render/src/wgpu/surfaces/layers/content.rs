use std::collections::BTreeSet;
use std::rc::Rc;

use yu_gfx::LayerId;

use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::surfaces::fnv_mix;
use crate::wgpu::surfaces::layers::LayerSurfaces;

impl LayerSurfaces {
    pub fn content(&self, id: &LayerId) -> Option<&Content> {
        self.layers.get(id).and_then(|state| state.content.as_ref())
    }

    pub fn materialized_layers(&self) -> Vec<(LayerId, Rc<TexRef>)> {
        self.layers
            .iter()
            .filter_map(|(id, state)| {
                state
                    .content
                    .as_ref()
                    .map(|content| (id.clone(), Rc::clone(&content.tex)))
            })
            .collect()
    }

    pub fn materialized_layer_logical(&self) -> Vec<(LayerId, u32, u32)> {
        self.layers
            .iter()
            .filter_map(|(id, state)| {
                state
                    .content
                    .as_ref()
                    .map(|content| (id.clone(), content.width, content.height))
            })
            .collect()
    }

    pub fn live_texture_ids(&self, out: &mut BTreeSet<u64>) {
        self.visit_textures(&mut |id, _| {
            out.insert(id);
        });
    }

    pub(crate) fn owned_count(&self) -> usize {
        self.checked_out.len() + self.pending.len() + self.stats.pooled
    }

    pub(crate) fn visit_textures(&self, visit: &mut impl FnMut(u64, usize)) {
        for state in self.layers.values() {
            for content in state
                .content
                .iter()
                .chain(&state.raw)
                .chain(state.retry_prefix.iter().map(|(_, _, saved)| saved))
            {
                visit(content.tex.id, content.tex.bytes());
            }
        }
        for tex in self
            .pool
            .values()
            .flatten()
            .chain(&self.checked_out)
            .chain(self.pending.iter().map(|(_, tex)| tex))
        {
            visit(tex.id, tex.bytes());
        }
    }

    pub fn prepare_image_suffix(&mut self, id: &LayerId, prefix: u64) -> Option<(usize, Content)> {
        let state = self.layers.get_mut(id)?;
        if state.applied.last().is_some_and(|&(seq, _)| seq == prefix) {
            let content = state.raw.as_ref().or(state.content.as_ref())?.clone();
            let len = state.applied.len();
            state.retry_prefix = Some((prefix, len, content.clone()));
            return Some((len, content));
        }
        let (saved_prefix, len, content) = state.retry_prefix.as_ref()?;
        if *saved_prefix != prefix || state.applied.get(len - 1)?.0 != prefix {
            return None;
        }
        let (len, content) = (*len, content.clone());
        state.applied.truncate(len);
        state.content = Some(content.clone());
        state.raw = None;
        state.text_rev = 0;
        state.text_sig = 0;
        state.raw_hash = 0;
        Some((len, content))
    }

    pub fn retain_failed_image_prefixes(&mut self, failed: &BTreeSet<Vec<u8>>) {
        for (id, state) in &mut self.layers {
            if !failed.contains(id.as_bytes()) {
                state.retry_prefix = None;
            }
        }
    }

    pub fn last_applied_seq(&self, id: &LayerId) -> Option<u64> {
        self.layers.get(id)?.applied.last().map(|(seq, _)| *seq)
    }

    pub fn applied_content_before(&self, id: &LayerId, base: u64, consumer_seq: u64) -> Option<&Content> {
        let state = self.layers.get(id)?;
        if state.base != base || state.raw.is_some() {
            return None;
        }
        let (last_seq, _) = *state.applied.last()?;
        if last_seq >= consumer_seq {
            return None;
        }
        state.content.as_ref()
    }

    pub fn has_state(&self, id: &LayerId) -> bool {
        self.layers
            .get(id)
            .is_some_and(|state| !state.applied.is_empty() || state.content.is_some())
    }

    pub fn sync_base(&mut self, id: &LayerId, base: u64) -> bool {
        let state = self.layers.entry(id.clone()).or_default();
        if state.base == base {
            return false;
        }
        state.base = base;
        state.clear();
        true
    }

    pub fn applied_at(&self, id: &LayerId, index: usize) -> Option<(u64, u64)> {
        self.layers.get(id)?.applied.get(index).copied()
    }

    pub fn clear_content(&mut self, id: &LayerId) {
        if let Some(state) = self.layers.get_mut(id) {
            state.content = None;
            state.raw = None;
            state.text_rev = 0;
            state.text_sig = 0;
            state.raw_hash = 0;
        }
    }

    pub fn applied_len(&self, id: &LayerId) -> usize {
        self.layers.get(id).map_or(0, |state| state.applied.len())
    }

    pub fn truncate_applied(&mut self, id: &LayerId, index: usize) {
        if let Some(state) = self.layers.get_mut(id) {
            state.applied.truncate(index);
        }
    }

    pub fn push_applied(&mut self, id: &LayerId, entry: (u64, u64)) {
        let state = self.layers.entry(id.clone()).or_default();
        state.applied.push(entry);
    }

    pub fn set_content(&mut self, id: &LayerId, content: Content) {
        let state = self.layers.entry(id.clone()).or_default();
        state.content = Some(content);

        state.text_rev = 0;
        state.text_sig = 0;
        state.raw_hash = 0;
        state.raw = None;
    }

    pub fn set_text_content(&mut self, id: &LayerId, content: Content, raw: Content) {
        let state = self.layers.entry(id.clone()).or_default();
        state.content = Some(content);
        state.raw = Some(raw);
    }

    pub fn set_sampled(&mut self, id: &LayerId, content: Content) {
        let state = self.layers.entry(id.clone()).or_default();
        state.content = Some(content);
        state.raw = None;
    }

    pub fn text_state(&self, id: &LayerId) -> (u64, u64, u64) {
        self.layers
            .get(id)
            .map(|state| (state.text_rev, state.text_sig, state.raw_hash))
            .unwrap_or((0, 0, 0))
    }

    pub fn note_text_baked(&mut self, id: &LayerId, rev: u64, sig: u64, raw_hash: u64) {
        let state = self.layers.entry(id.clone()).or_default();
        state.text_rev = rev;
        state.text_sig = sig;
        state.raw_hash = raw_hash;
    }

    pub fn set_raw(&mut self, id: &LayerId, content: Content) {
        let state = self.layers.entry(id.clone()).or_default();
        state.raw = Some(content);
    }

    pub fn raw_identity(&self, id: &LayerId) -> Option<u64> {
        let state = self.layers.get(id)?;
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        fnv_mix(&mut hash, state.base);
        for (seq, sig) in &state.applied {
            fnv_mix(&mut hash, *seq);
            fnv_mix(&mut hash, *sig);
        }
        Some(hash)
    }

    pub fn raw_content(&self, id: &LayerId) -> Option<Content> {
        self.layers.get(id).and_then(|state| state.raw.clone())
    }

    pub fn content_trim_bounds(&self, key: (u64, u64, i64)) -> Option<Option<(i64, i64, i64, i64)>> {
        self.content_trim.get(&key).copied()
    }

    pub fn set_content_trim_bounds(&mut self, key: (u64, u64, i64), bounds: Option<(i64, i64, i64, i64)>) {
        if self.content_trim.len() >= 256 && !self.content_trim.contains_key(&key) {
            self.content_trim.clear();
        }
        self.content_trim.insert(key, bounds);
    }
}
