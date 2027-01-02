use crate::layer::LayerId;
use crate::state::GfxState;
use crate::state::frame::FrameParts;

impl GfxState {
    pub(super) fn collect_readers<'a>(&'a self, parts: &mut FrameParts<'a>) {
        let mut window_roots: Vec<&'a LayerId> = Vec::new();
        if self.windows_state.windows.get(&0).is_none_or(|w| w.visible) {
            let main = self
                .windows_state
                .windows
                .get(&0)
                .and_then(|w| w.layer_set.as_ref())
                .unwrap_or(&self.config.main_layer_set);
            window_roots.push(main);
        }
        for (no, window) in &self.windows_state.windows {
            if *no == 0 || !window.visible {
                continue;
            }
            if let Some(set) = &window.layer_set {
                window_roots.push(set);
            }
        }

        let mut readers = self.collect_composited(window_roots.into_iter(), &mut parts.probe);
        readers.extend(self.text.text_draws.keys());
        if let Some(target) = parts.text_layout.as_ref().and_then(|l| l.target.as_ref())
            && let Some((key, _)) = self.tree.nodes.get_key_value(target)
        {
            readers.insert(key);
        }

        let mut queue: Vec<&'a LayerId> = readers.iter().copied().collect();
        while let Some(id) = queue.pop() {
            let Some(node) = self.tree.nodes.get(id) else {
                continue;
            };
            for other in [
                node.layer.transition.as_ref().and_then(|t| t.tid.as_ref()),
                node.layer.mask.as_ref(),
            ]
            .into_iter()
            .flatten()
            {
                if readers.insert(other) {
                    queue.push(other);
                }
            }
        }
        parts.readers = readers;
    }
}
