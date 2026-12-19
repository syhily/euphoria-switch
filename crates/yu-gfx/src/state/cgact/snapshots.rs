use crate::CopySource;
use crate::TextureRef;
use crate::layer::CopyId;
use crate::op::CopyOp;
use crate::op::OpStatus;
use crate::state::GfxState;

impl GfxState {
    pub(crate) fn copy_source_unresolvable(&self, c: &CopyOp) -> bool {
        if c.has_frozen_empty_source() {
            return false;
        }
        let Some(layer) = (match &c.source {
            CopySource::Layer(id) => self.nodes.get(id),
            _ => None,
        }) else {
            return false;
        };
        if layer.layer.is_group() {
            return false;
        }
        let texture = match &c.source_texture {
            Some(t) if layer.layer.texture != *t => t,
            _ => &layer.layer.texture,
        };
        match texture {
            TextureRef::Snapshot(id) => !self.snapshot_materializable(*id, 8),
            TextureRef::None => true,
            _ => false,
        }
    }

    pub(crate) fn snapshot_materializable(&self, id: CopyId, depth: u8) -> bool {
        if self.frozen_pixels.contains_key(&id) || self.baked_copies.borrow().contains(&id) {
            return true;
        }
        if self.screen_snapshots.contains_key(&id) {
            return true;
        }
        let Some(copy) = self.copy_log.iter().rev().find(|c| c.id == id) else {
            return false;
        };
        if copy.status != OpStatus::Executable || depth == 0 {
            return false;
        }
        match &copy.source_texture {
            Some(TextureRef::Snapshot(pid)) => self.snapshot_materializable(*pid, depth - 1),
            Some(TextureRef::None) => copy.has_frozen_empty_source(),
            Some(_) => true,
            None => match &copy.source {
                CopySource::Layer(l) | CopySource::Group(l) => self.nodes.contains_key(l),
                CopySource::Screen(_) => true,
            },
        }
    }

    pub fn snapshot_readers(&self) -> rustc_hash::FxHashMap<CopyId, u64> {
        let mut reads = rustc_hash::FxHashMap::<CopyId, u64>::default();

        for (id, seqs) in &self.snapshot_reads {
            if let Some(&(seq, _)) = seqs.last() {
                reads.insert(*id, seq);
            }
        }
        #[cfg(debug_assertions)]
        {
            let oracle = self.scan_snapshot_readers();
            debug_assert_eq!(
                reads, oracle,
                "the snapshot_reads index disagrees with a full scan (index maintenance missed a log path)"
            );
        }
        for node in self.nodes.values() {
            if let TextureRef::Snapshot(id) = node.layer.texture {
                reads.insert(id, u64::MAX);
            }
        }
        if !self.screen_snapshots.is_empty() {
            for (id, snapshot) in &self.screen_snapshots {
                if snapshot.frame == self.frame {
                    reads.insert(*id, u64::MAX);
                }
            }
        }
        reads
    }

    #[cfg(debug_assertions)]
    pub fn scan_snapshot_readers(&self) -> rustc_hash::FxHashMap<CopyId, u64> {
        let mut reads = rustc_hash::FxHashMap::<CopyId, u64>::default();
        {
            let mut note = |id: CopyId, seq: u64| {
                let slot = reads.entry(id).or_default();
                *slot = (*slot).max(seq);
            };
            for op in &self.image_log {
                if op.status != OpStatus::Executable {
                    continue;
                }
                if let Some(TextureRef::Snapshot(id)) = op.source_texture {
                    note(id, op.seq);
                }
            }
            for copy in &self.copy_log {
                if copy.status != OpStatus::Executable {
                    continue;
                }
                if let Some(TextureRef::Snapshot(id)) = copy.source_texture {
                    note(id, copy.seq);
                }
            }
        }
        reads
    }
}
