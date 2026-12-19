use crate::CopySource;
use crate::layer::LayerId;
use crate::op::OpStatus;
use crate::state::GfxState;
use crate::state::frame::FrameParts;
impl GfxState {
    pub(super) fn collect_readers<'a>(&'a self, parts: &mut FrameParts<'a>) {
        parts.needed_sources = parts.copy_reads.clone();

        let mut read_groups: rustc_hash::FxHashSet<LayerId> = rustc_hash::FxHashSet::default();
        for copy in &self.copy_log {
            if copy.status != OpStatus::Executable {
                continue;
            }
            if let CopySource::Group(id) = &copy.source {
                if self.nodes.get(id).is_some_and(|n| n.layer.is_group()) {
                    read_groups.insert(id.clone());
                }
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
                    read_groups.insert(source.clone());
                }
            }
        }
        for id in &parts.snapshot_layers {
            if self.nodes.get(id).is_some_and(|n| n.layer.is_group()) {
                read_groups.insert(id.clone());
            }
        }

        let mut window_roots: Vec<LayerId> = Vec::new();
        if self.windows.get(&0).is_none_or(|w| w.visible) {
            let main = self
                .windows
                .get(&0)
                .and_then(|w| w.layer_set.clone())
                .unwrap_or_else(|| self.config.main_layer_set.clone());
            window_roots.push(main);
        }
        for (no, window) in &self.windows {
            if *no == 0 || !window.visible {
                continue;
            }
            if let Some(set) = &window.layer_set {
                window_roots.push(set.clone());
            }
        }

        let mut readers = self.collect_composited(&window_roots, &mut parts.probe);
        readers.extend(parts.copy_reads.iter().cloned());
        readers.extend(parts.snapshot_layers.iter().cloned());
        for id in self.text_draws.keys() {
            readers.insert(id.clone());
        }
        if let Some(target) = parts.text_layout.as_ref().and_then(|l| l.target.clone()) {
            readers.insert(target);
        }
        {
            let roots: Vec<LayerId> = read_groups.iter().cloned().collect();
            readers.extend(self.collect_composited(&roots, &mut parts.probe));
        }

        let mut queue: Vec<LayerId> = readers.iter().cloned().collect();
        while let Some(id) = queue.pop() {
            let Some(node) = self.nodes.get(&id) else {
                continue;
            };
            let mut cross: Vec<LayerId> = Vec::new();
            if let Some(tid) = node.layer.transition.as_ref().and_then(|t| t.tid.as_ref()) {
                cross.push(tid.clone());
            }
            if let Some(mask) = &node.layer.mask {
                cross.push(mask.clone());
            }
            for other in cross {
                let is_group = self.nodes.get(&other).is_some_and(|n| n.layer.is_group());
                if readers.insert(other.clone()) {
                    queue.push(other.clone());
                }
                if is_group && read_groups.insert(other.clone()) {
                    let more = self.collect_composited(std::slice::from_ref(&other), &mut parts.probe);
                    for id in more {
                        if readers.insert(id.clone()) {
                            queue.push(id);
                        }
                    }
                }
            }
        }
        parts.readers = readers;
    }
}
