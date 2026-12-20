use crate::CopySource;
use crate::layer::LayerId;
use crate::op::OpStatus;
use crate::state::GfxState;
use crate::state::frame::FrameParts;

impl GfxState {
    pub(super) fn collect_readers<'a>(&'a self, parts: &mut FrameParts<'a>) {
        parts.needed_sources = parts.copy_reads.clone();

        let mut read_groups: rustc_hash::FxHashSet<&'a LayerId> = rustc_hash::FxHashSet::default();
        for copy in &self.copy_log {
            if copy.status != OpStatus::Executable {
                continue;
            }
            if let CopySource::Group(id) = &copy.source
                && self.nodes.get(id).is_some_and(|n| n.layer.is_group())
            {
                read_groups.insert(id);
            }
        }
        for op in &self.image_log {
            if op.status != OpStatus::Executable {
                continue;
            }
            for source in std::iter::once(&op.source)
                .chain(op.source2.iter())
                .chain(op.source3.iter())
            {
                if self.nodes.get(source).is_some_and(|n| n.layer.is_group()) {
                    read_groups.insert(source);
                }
            }
        }
        for id in parts.snapshot_layers.iter().copied() {
            if self.nodes.get(id).is_some_and(|n| n.layer.is_group()) {
                read_groups.insert(id);
            }
        }

        let mut window_roots: Vec<&'a LayerId> = Vec::new();
        if self.windows.get(&0).is_none_or(|w| w.visible) {
            let main = self
                .windows
                .get(&0)
                .and_then(|w| w.layer_set.as_ref())
                .unwrap_or(&self.config.main_layer_set);
            window_roots.push(main);
        }
        for (no, window) in &self.windows {
            if *no == 0 || !window.visible {
                continue;
            }
            if let Some(set) = &window.layer_set {
                window_roots.push(set);
            }
        }

        let mut readers = self.collect_composited(window_roots.into_iter(), &mut parts.probe);
        readers.extend(parts.copy_reads.iter().copied());
        readers.extend(parts.snapshot_layers.iter().copied());
        readers.extend(self.text_draws.keys());
        if let Some(target) = parts.text_layout.as_ref().and_then(|l| l.target.as_ref())
            && let Some((key, _)) = self.nodes.get_key_value(target)
        {
            readers.insert(key);
        }
        readers.extend(self.collect_composited(read_groups.iter().copied(), &mut parts.probe));

        let mut queue: Vec<&'a LayerId> = readers.iter().copied().collect();
        while let Some(id) = queue.pop() {
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            for other in [
                node.layer.transition.as_ref().and_then(|t| t.tid.as_ref()),
                node.layer.mask.as_ref(),
            ]
            .into_iter()
            .flatten()
            {
                let is_group = self.nodes.get(other).is_some_and(|n| n.layer.is_group());
                if readers.insert(other) {
                    queue.push(other);
                }
                if is_group && read_groups.insert(other) {
                    for more in self.collect_composited(std::iter::once(other), &mut parts.probe) {
                        if readers.insert(more) {
                            queue.push(more);
                        }
                    }
                }
            }
        }
        parts.readers = readers;
    }
}
