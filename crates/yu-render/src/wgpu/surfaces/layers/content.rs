use std::collections::BTreeSet;
use std::rc::Rc;

use yu_gfx::LayerId;

use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::surfaces::layers::LayerSurfaces;

impl LayerSurfaces {
    pub(crate) fn content(&self, id: &LayerId) -> Option<&Content> {
        self.layers.get(id).and_then(|state| state.content.as_ref())
    }

    pub(crate) fn materialized_layers(&self) -> Vec<(LayerId, Rc<TexRef>)> {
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

    pub(crate) fn holds_texture(&self, id: u64) -> Vec<&'static str> {
        let mut holders = Vec::new();
        if self.layers.values().any(|state| {
            state
                .content
                .iter()
                .chain(&state.raw)
                .any(|content| content.tex.id == id)
        }) {
            holders.push("surfaces.layers");
        }
        if self.checked_out.iter().any(|tex| tex.id == id) {
            holders.push("surfaces.checked_out");
        }
        if self.pending.iter().any(|(_, tex)| tex.id == id) {
            holders.push("surfaces.pending");
        }
        if self.pool.values().flatten().any(|tex| tex.id == id) {
            holders.push("surfaces.pool");
        }
        holders
    }

    pub(crate) fn live_texture_ids(&self, out: &mut BTreeSet<u64>) {
        self.visit_textures(&mut |id, _| {
            out.insert(id);
        });
    }

    pub(crate) fn visit_textures(&self, visit: &mut impl FnMut(u64, usize)) {
        for state in self.layers.values() {
            for content in state.content.iter().chain(&state.raw) {
                visit(content.tex.id, content.tex.bytes());
            }
        }
        for tex in self
            .pool
            .values()
            .flatten()
            .chain(self.checked_out.iter().map(Rc::as_ref))
            .chain(self.pending.iter().map(|(_, tex)| tex))
        {
            visit(tex.id, tex.bytes());
        }
    }

    pub(crate) fn sync_base(&mut self, id: &LayerId, base: u64) -> bool {
        let state = self.layers.entry(id.clone()).or_default();
        if state.base == base {
            return false;
        }
        state.base = base;
        state.clear();
        true
    }

    pub(crate) fn set_text_content(&mut self, id: &LayerId, content: Content, raw: Content) {
        let state = self.layers.entry(id.clone()).or_default();
        state.content = Some(content);
        state.raw = Some(raw);
    }

    pub(crate) fn text_state(&self, id: &LayerId) -> (u64, u64, u64) {
        self.layers
            .get(id)
            .map_or((0, 0, 0), |state| (state.text_rev, state.text_sig, state.raw_hash))
    }

    pub(crate) fn note_text_baked(&mut self, id: &LayerId, rev: u64, sig: u64, raw_hash: u64) {
        let state = self.layers.entry(id.clone()).or_default();
        state.text_rev = rev;
        state.text_sig = sig;
        state.raw_hash = raw_hash;
    }

    pub(crate) fn raw_content(&self, id: &LayerId) -> Option<Content> {
        self.layers.get(id).and_then(|state| state.raw.clone())
    }
}
