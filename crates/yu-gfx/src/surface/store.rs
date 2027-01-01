use std::rc::Rc;

use rustc_hash::FxHashMap;
use smallvec::smallvec;

use crate::layer::CopyId;
use crate::layer::LayerId;
use crate::surface::FrozenSurface;
use crate::surface::command::SurfaceCommand;
use crate::surface::command::SurfaceCommandKind;
use crate::surface::command::SurfaceOp;
use crate::surface::session::SurfaceInput;
use crate::surface::session::SurfaceOutcome;
use crate::surface::session::SurfaceSession;
use crate::surface::session::SurfaceSink;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum CopySource {
    Root,

    Group,

    Layer,

    Snapshot,

    Missing,
}

impl CopySource {
    pub const ALL: [Self; 5] = [Self::Root, Self::Group, Self::Layer, Self::Snapshot, Self::Missing];

    pub const COUNT: usize = Self::ALL.len();

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Root => "root",
            Self::Group => "group",
            Self::Layer => "layer",
            Self::Snapshot => "snapshot",
            Self::Missing => "missing",
        }
    }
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

    pub version: Option<Rc<SurfaceVersion>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SurfaceStats {
    pub commands: u64,

    pub versions_created: u64,

    pub resident_layers: usize,

    pub installed_bytes: usize,

    pub pinned_bytes: usize,

    pub cow_bytes: u64,

    pub flushes: u64,

    pub apply_us: u64,

    pub retired: u64,

    pub cpu_pixels_bytes: usize,

    pub kind_calls: [u64; SurfaceCommandKind::COUNT],

    pub kind_gpu: [u64; SurfaceCommandKind::COUNT],

    pub kind_us: [u64; SurfaceCommandKind::COUNT],

    pub copy_sources: [u64; CopySource::COUNT],
}

#[derive(Default)]
pub struct SurfaceStore {
    slots: FxHashMap<LayerId, SurfaceSlot>,
    session: SurfaceSession,
    next_version: u64,
    next_stamp: u64,
    versions_created: u64,
    cow_bytes: u64,
    apply_us: u64,
    retired: u64,
    kind_calls: [u64; SurfaceCommandKind::COUNT],
    kind_gpu: [u64; SurfaceCommandKind::COUNT],
    kind_us: [u64; SurfaceCommandKind::COUNT],
    copy_sources: [u64; CopySource::COUNT],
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
            self.cow_bytes = self.cow_bytes.saturating_add(previous.shared_pixel_bytes() as u64);
        }
        self.next_version = self.next_version.wrapping_add(1);
        self.versions_created = self.versions_created.saturating_add(1);
        self.next_stamp = self.next_stamp.wrapping_add(1);
        let kind = op.kind().index();
        self.kind_calls[kind] = self.kind_calls[kind].saturating_add(1);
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
        self.apply_us = self.apply_us.saturating_add(elapsed);
        let kind = command.op.kind().index();
        self.kind_us[kind] = self.kind_us[kind].saturating_add(elapsed);
        if matches!(outcome, SurfaceOutcome::Gpu(_)) {
            self.kind_gpu[kind] = self.kind_gpu[kind].saturating_add(1);
        }
        outcome
    }

    pub fn note_copy_source(&mut self, source: CopySource) {
        let index = source.index();
        self.copy_sources[index] = self.copy_sources[index].saturating_add(1);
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
        self.slots.remove(layer);
    }

    pub fn reset(&mut self, layer: &LayerId) {
        let slot = self.slots.entry(layer.clone()).or_insert_with(SurfaceSlot::empty);
        slot.epoch = slot.epoch.wrapping_add(1);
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
                slot.current = None;
                slot.authority = SurfaceAuthority::Legacy;
                self.retired = self.retired.saturating_add(1);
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
            version: slot.current.clone(),
        })
    }

    pub fn commands(&self) -> &[SurfaceCommand] {
        self.session.commands()
    }

    pub fn stats(&self) -> SurfaceStats {
        let mut stats = SurfaceStats {
            commands: self.session.recorded(),
            versions_created: self.versions_created,
            cow_bytes: self.cow_bytes,
            flushes: self.session.flushes(),
            apply_us: self.apply_us,
            retired: self.retired,
            kind_calls: self.kind_calls,
            kind_gpu: self.kind_gpu,
            kind_us: self.kind_us,
            copy_sources: self.copy_sources,
            ..SurfaceStats::default()
        };
        for slot in self.slots.values() {
            let Some(version) = &slot.current else {
                continue;
            };
            if slot.authority != SurfaceAuthority::Resident {
                continue;
            }
            stats.resident_layers += 1;
            stats.cpu_pixels_bytes += version.content.cpu_pixels_bytes();
            let bytes = version.pixel_bytes();
            if version.snapshot.is_some() {
                stats.pinned_bytes += bytes;
            } else {
                stats.installed_bytes += bytes;
            }
        }
        stats
    }

    fn installed_bytes(&self) -> usize {
        self.slots
            .values()
            .filter_map(|slot| slot.current.as_ref())
            .filter(|version| version.snapshot.is_none())
            .map(|version| version.pixel_bytes())
            .sum()
    }

    fn evict_installed(&mut self, keep: &LayerId) {
        while self.installed_bytes() > MAX_INSTALLED_BYTES {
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
            slot.current = None;
            slot.authority = SurfaceAuthority::Legacy;
        }
    }
}
