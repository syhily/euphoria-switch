mod stats;

use std::rc::Rc;

use rustc_hash::FxHashMap;
use smallvec::smallvec;
pub use stats::CopySource;
pub use stats::FreezeRefusal;
pub use stats::SurfaceStats;

use crate::layer::CopyId;
use crate::layer::LayerId;
use crate::surface::FrozenSurface;
use crate::surface::command::SurfaceCommand;
use crate::surface::command::SurfaceOp;
use crate::surface::session::SurfaceInput;
use crate::surface::session::SurfaceOutcome;
use crate::surface::session::SurfaceSession;
use crate::surface::session::SurfaceSink;
use crate::surface::store::stats::StoreCounters;
use crate::surface::version::SurfaceKey;
use crate::surface::version::SurfaceSource;
use crate::surface::version::SurfaceVersion;
use crate::surface::version::SurfaceVersionId;

const MAX_INSTALLED_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceAuthority {
    Legacy,

    Resident,
}

struct SurfaceSlot {
    epoch: u64,

    authority: SurfaceAuthority,

    current: Option<Rc<SurfaceVersion>>,

    stamp: u64,
}

impl SurfaceSlot {
    fn empty() -> Self {
        Self {
            epoch: 0,
            authority: SurfaceAuthority::Legacy,
            current: None,
            stamp: 0,
        }
    }
}

pub struct SurfaceEntry {
    pub layer: LayerId,

    pub epoch: u64,

    pub authority: SurfaceAuthority,

    pub stamp: u64,

    pub version: Option<Rc<SurfaceVersion>>,
}

#[derive(Default)]
pub struct SurfaceStore {
    slots: FxHashMap<LayerId, SurfaceSlot>,
    session: SurfaceSession,
    next_version: u64,
    next_stamp: u64,
    installed_total: usize,
    counters: StoreCounters,
}

fn installed_bytes_of(version: &SurfaceVersion) -> usize {
    if version.snapshot.is_none() {
        version.pixel_bytes()
    } else {
        0
    }
}

impl SurfaceStore {
    pub fn set_sink(&mut self, sink: Box<dyn SurfaceSink>) {
        self.session.set_sink(sink);
    }

    pub fn authority(&self, layer: &LayerId) -> SurfaceAuthority {
        self.slots
            .get(layer)
            .map_or(SurfaceAuthority::Legacy, |slot| slot.authority)
    }

    pub fn epoch(&self, layer: &LayerId) -> u64 {
        self.slots.get(layer).map_or(0, |slot| slot.epoch)
    }

    pub fn current(&self, layer: &LayerId) -> Option<Rc<SurfaceVersion>> {
        self.slots.get(layer)?.current.clone()
    }

    pub fn reserve(&self) -> SurfaceVersionId {
        SurfaceVersionId::new(self.next_version.wrapping_add(1))
    }

    pub fn publish(
        &mut self,
        mut command: SurfaceCommand,
        snapshot: Option<CopyId>,
        content: Rc<FrozenSurface>,
    ) -> Rc<SurfaceVersion> {
        let reserved = self.reserve();
        if command.result != reserved {
            command.result = reserved;
        }
        self.insert(command, snapshot, content)
    }

    pub fn install(
        &mut self,
        layer: &LayerId,
        seq: u64,
        source: SurfaceSource,
        content: Rc<FrozenSurface>,
    ) -> Rc<SurfaceVersion> {
        let id = self.reserve();
        self.insert(
            SurfaceCommand {
                seq,
                target: SurfaceKey {
                    layer: layer.clone(),
                    epoch: self.slots.get(layer).map_or(0, |slot| slot.epoch),
                },
                op: SurfaceOp::CatchUp,
                sources: smallvec![source],
                result: id,
            },
            None,
            content,
        )
    }

    fn insert(
        &mut self,
        command: SurfaceCommand,
        snapshot: Option<CopyId>,
        content: Rc<FrozenSurface>,
    ) -> Rc<SurfaceVersion> {
        let SurfaceCommand {
            seq,
            target,
            op,
            sources,
            result,
        } = command;
        let layer = &target.layer;
        let slot = self.slots.entry(layer.clone()).or_insert_with(SurfaceSlot::empty);
        if let Some(previous) = &slot.current {
            self.counters.note_cow(previous.shared_pixel_bytes() as u64);
            self.installed_total = self.installed_total.saturating_sub(installed_bytes_of(previous));
        }
        self.next_version = self.next_version.wrapping_add(1);
        self.next_stamp = self.next_stamp.wrapping_add(1);
        self.counters.note_publish(&op);
        let id = result;
        let key = SurfaceKey {
            layer: layer.clone(),
            epoch: slot.epoch,
        };
        let version = Rc::new(SurfaceVersion::new(
            id,
            key.clone(),
            seq,
            op.kind(),
            sources.clone(),
            snapshot,
            content,
        ));
        slot.current = Some(Rc::clone(&version));
        self.installed_total = self.installed_total.saturating_add(installed_bytes_of(&version));
        slot.authority = SurfaceAuthority::Resident;
        slot.stamp = self.next_stamp;
        self.session.record(SurfaceCommand {
            seq,
            target: key,
            op,
            sources,
            result: id,
        });
        self.evict_installed(layer);
        version
    }

    pub fn execute(&mut self, command: &SurfaceCommand, input: &[SurfaceInput]) -> SurfaceOutcome {
        let started = std::time::Instant::now();
        let outcome = self.session.execute(command, input);
        let elapsed = started.elapsed().as_micros() as u64;
        let gpu = matches!(outcome, SurfaceOutcome::Gpu(_));
        self.counters.note_apply(&command.op, elapsed, gpu);
        outcome
    }

    pub fn supports(&self, op: &SurfaceOp) -> bool {
        self.session.supports(op)
    }

    pub fn touch(&mut self, layer: &LayerId) {
        self.next_stamp = self.next_stamp.wrapping_add(1);
        if let Some(slot) = self.slots.get_mut(layer) {
            slot.stamp = self.next_stamp;
        }
    }

    pub fn drop_slot(&mut self, layer: &LayerId) {
        if let Some(slot) = self.slots.remove(layer)
            && let Some(version) = &slot.current
        {
            self.installed_total = self.installed_total.saturating_sub(installed_bytes_of(version));
        }
    }

    pub fn evict_pixels(
        &mut self,
        reload: &crate::state::AssetLoader,
        store_held: &std::collections::BTreeSet<usize>,
        cap: usize,
    ) -> usize {
        let mut order: Vec<(LayerId, u64)> = self
            .slots
            .iter()
            .filter(|(_, slot)| slot.current.is_some())
            .map(|(layer, slot)| (layer.clone(), slot.stamp))
            .collect();
        order.sort_by_key(|(_, stamp)| *stamp);
        let mut evicted = 0usize;
        for (layer, _) in order {
            if evicted >= cap {
                break;
            }
            let Some(slot) = self.slots.get_mut(&layer) else {
                continue;
            };
            let Some(version) = &slot.current else {
                continue;
            };
            if let Some(next) = version.evicted(reload, store_held) {
                slot.current = Some(next);
                evicted += 1;
            }
        }
        evicted
    }

    pub fn cpu_pixels_bytes(&self) -> usize {
        let mut leaves = std::collections::BTreeMap::new();
        for slot in self.slots.values() {
            let Some(version) = &slot.current else {
                continue;
            };
            version.visit_cpu_leaves(&mut |leaf, bytes, _, _| {
                leaves.insert(leaf, bytes);
            });
        }
        leaves.values().sum()
    }

    pub fn reset(&mut self, layer: &LayerId) {
        let slot = self.slots.entry(layer.clone()).or_insert_with(SurfaceSlot::empty);
        slot.epoch = slot.epoch.wrapping_add(1);
        if let Some(version) = &slot.current {
            self.installed_total = self.installed_total.saturating_sub(installed_bytes_of(version));
        }
        slot.current = None;
        slot.authority = SurfaceAuthority::Legacy;
    }

    pub fn swap(&mut self, a: &LayerId, b: &LayerId) {
        if a == b {
            return;
        }
        let a_slot = self.slots.remove(a);
        let b_slot = self.slots.remove(b);
        if let Some(slot) = a_slot {
            self.slots.insert(b.clone(), slot);
        }
        if let Some(slot) = b_slot {
            self.slots.insert(a.clone(), slot);
        }
    }

    pub fn retire_stale(&mut self, keep: impl Fn(&LayerId, &SurfaceVersion) -> bool) {
        for (layer, slot) in self.slots.iter_mut() {
            let Some(version) = &slot.current else {
                continue;
            };
            if version.snapshot.is_some() && !keep(layer, version) {
                self.installed_total = self.installed_total.saturating_sub(installed_bytes_of(version));
                slot.current = None;
                slot.authority = SurfaceAuthority::Legacy;
                self.counters.note_retired();
            }
        }
    }

    pub fn begin_tick(&mut self) {
        self.session.begin_tick();
    }

    pub fn end_tick(&mut self) {
        self.session.end_tick();
    }

    pub fn entries(&self) -> impl Iterator<Item = SurfaceEntry> + '_ {
        self.slots.iter().map(|(layer, slot)| SurfaceEntry {
            layer: layer.clone(),
            epoch: slot.epoch,
            authority: slot.authority,
            stamp: slot.stamp,
            version: slot.current.clone(),
        })
    }

    pub fn commands(&self) -> &[SurfaceCommand] {
        self.session.commands()
    }

    fn evict_installed(&mut self, keep: &LayerId) {
        while self.installed_total > MAX_INSTALLED_BYTES {
            let victim = self
                .slots
                .iter()
                .filter(|(layer, slot)| {
                    *layer != keep && slot.current.as_ref().is_some_and(|version| version.snapshot.is_none())
                })
                .min_by_key(|(_, slot)| slot.stamp)
                .map(|(layer, _)| layer.clone());
            let Some(victim) = victim else {
                break;
            };
            let Some(slot) = self.slots.get_mut(&victim) else {
                break;
            };
            if let Some(version) = &slot.current {
                self.installed_total = self.installed_total.saturating_sub(installed_bytes_of(version));
            }
            slot.current = None;
            slot.authority = SurfaceAuthority::Legacy;
        }
    }
}
