use std::cell::Cell;
use std::cell::OnceCell;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::rc::Weak;
use std::time::Duration;
use std::time::Instant;

use yu_diag::Diag;

use crate::HoldKind;
use crate::SizeU32;
use crate::surface::PaintPatch;
use crate::surface::PixelStorage;
use crate::surface::Pixels;
use crate::surface::Texture;
use crate::surface::composite::Composite;
use crate::surface::composite::GpuCompositePlan;

const MAX_PENDING_DEPTH: u8 = 16;

// Enforcement runs at FrameEnd and the presenter reads a snapshot after it in the same
// tick, so the next FrameEnd must still see that read as warm.
pub(crate) const DEFAULT_PIXEL_WARM_TICKS: u64 = 2;

pub const RELOAD_GAP_EDGES_SECS: [f64; 6] = [1.0, 2.0, 5.0, 10.0, 30.0, 60.0];

pub const RELOAD_GAP_BUCKETS: usize = RELOAD_GAP_EDGES_SECS.len() + 1;

pub type ReloadGaps = [u64; RELOAD_GAP_BUCKETS];

pub fn reload_gap_bucket(gap: Duration) -> usize {
    let secs = gap.as_secs_f64();
    RELOAD_GAP_EDGES_SECS
        .iter()
        .position(|&edge| secs < edge)
        .unwrap_or(RELOAD_GAP_EDGES_SECS.len())
}

#[derive(Default)]
pub struct PendingCache(RefCell<Weak<Deferred>>);

pub type GpuReadback = Rc<dyn Fn() -> Result<Pixels, Diag>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelRegion {
    pub x: u32,

    pub y: u32,

    pub width: u32,

    pub height: u32,
}

pub type GpuRegionRead = Rc<dyn Fn(PixelRegion) -> Result<Pixels, Diag>>;

thread_local! {
    static READBACK_FAILURE: RefCell<Option<Diag>> = const { RefCell::new(None) };
    static PIXEL_CLOCK: Cell<u64> = const { Cell::new(0) };
    static PIXEL_WARM_TICKS: Cell<u64> = const { Cell::new(DEFAULT_PIXEL_WARM_TICKS) };
    static PIXEL_RELOAD_GAPS: RefCell<ReloadGaps> = const { RefCell::new([0; RELOAD_GAP_BUCKETS]) };
    static COMPOSITE_EXECUTE_NS: Cell<u64> = const { Cell::new(0) };
    static PIXEL_READ_LEAVES: RefCell<BTreeMap<usize, usize>> = const { RefCell::new(BTreeMap::new()) };
}

pub(crate) fn set_pixel_clock(tick: u64) {
    PIXEL_CLOCK.with(|clock| clock.set(tick));
}

pub(crate) fn pixel_clock() -> u64 {
    PIXEL_CLOCK.with(Cell::get)
}

pub(crate) fn set_pixel_warm_ticks(ticks: u64) {
    PIXEL_WARM_TICKS.with(|warm| warm.set(ticks));
}

pub(crate) fn pixel_leaf_is_hot(read_at: u64) -> bool {
    pixel_clock().saturating_sub(read_at) < PIXEL_WARM_TICKS.with(Cell::get)
}

pub(crate) fn note_readback_failure(diag: Diag) {
    READBACK_FAILURE.with(|slot| *slot.borrow_mut() = Some(diag));
}

pub(crate) fn take_readback_failure() -> Option<Diag> {
    READBACK_FAILURE.with(|slot| slot.borrow_mut().take())
}

pub(crate) fn note_pixel_read(address: usize, bytes: usize) {
    PIXEL_READ_LEAVES.with(|leaves| {
        leaves.borrow_mut().insert(address, bytes);
    });
}

pub(crate) fn take_pixel_read_bytes() -> usize {
    PIXEL_READ_LEAVES.with(|leaves| {
        let leaves = std::mem::take(&mut *leaves.borrow_mut());
        leaves.into_values().sum()
    })
}

pub fn pixel_reload_gaps() -> ReloadGaps {
    PIXEL_RELOAD_GAPS.with(|gaps| *gaps.borrow())
}

pub fn composite_execute_ns() -> u64 {
    COMPOSITE_EXECUTE_NS.with(Cell::get)
}

pub(crate) fn note_pixel_reload(evicted_at: Instant) {
    let bucket = reload_gap_bucket(evicted_at.elapsed());
    PIXEL_RELOAD_GAPS.with(|gaps| gaps.borrow_mut()[bucket] += 1);
}

fn note_composite_execute(elapsed: Duration) {
    let ns = u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX);
    COMPOSITE_EXECUTE_NS.with(|total| total.set(total.get().saturating_add(ns)));
}

impl PendingCache {
    pub(super) fn composite_storage(&self, op: Composite, depth: u8) -> PixelStorage {
        if depth >= MAX_PENDING_DEPTH {
            return PixelStorage::Ready(Pixels::new_as(op.execute(), HoldKind::LiveSurface));
        }
        let hit = self.0.borrow().upgrade().filter(|cached| cached.wraps(&op));
        PixelStorage::Composite(hit.unwrap_or_else(|| {
            let deferred = Rc::new(Deferred {
                depth: depth + 1,
                kind: DeferredKind::Composite(RefCell::new(Some(Box::new(op)))),
                result: OnceCell::new(),
                fallback: OnceCell::new(),
                read_at: Cell::new(0),
            });
            self.0.replace(Rc::downgrade(&deferred));
            deferred
        }))
    }
}

pub struct Deferred {
    depth: u8,
    kind: DeferredKind,
    result: OnceCell<Pixels>,
    fallback: OnceCell<Pixels>,
    read_at: Cell<u64>,
}

enum DeferredKind {
    Composite(RefCell<Option<Box<Composite>>>),
    Patched {
        base: Rc<Deferred>,
        paints: Vec<PaintPatch>,
    },
    Lazy {
        size: SizeU32,
        read: RefCell<Option<GpuReadback>>,
        region: RefCell<Option<GpuRegionRead>>,
        region_result: RefCell<Vec<(PixelRegion, Pixels)>>,
    },
}

impl Deferred {
    pub(crate) fn depth(&self) -> u8 {
        if self.result.get().is_some() { 0 } else { self.depth }
    }

    pub(crate) fn is_materialized(&self) -> bool {
        self.result.get().is_some()
    }

    pub(crate) fn visit_cpu_leaves(&self, visit: &mut impl FnMut(usize, usize, u64, bool)) {
        let rebuildable = self.rebuildable();
        if let Some(memo) = self.result.get() {
            visit(memo.as_ptr() as usize, memo.bytes(), self.read_at.get(), rebuildable);
        }
        match &self.kind {
            DeferredKind::Patched { base, .. } => base.visit_cpu_leaves(visit),
            DeferredKind::Composite(op) => {
                if let Some(op) = op.borrow().as_ref() {
                    for input in &op.inputs {
                        input.surface.visit_cpu_leaves(visit);
                    }
                }
            }
            DeferredKind::Lazy { region_result, .. } => {
                for (_, pixels) in region_result.borrow().iter() {
                    visit(
                        pixels.as_ptr() as usize,
                        pixels.bytes(),
                        self.read_at.get(),
                        rebuildable,
                    );
                }
            }
        }
    }

    pub(crate) fn note_read(&self) {
        self.read_at.set(pixel_clock());
    }

    pub(crate) fn rebuildable(&self) -> bool {
        match &self.kind {
            DeferredKind::Composite(op) => op.borrow().is_some(),
            DeferredKind::Patched { base, .. } => base.rebuildable(),
            DeferredKind::Lazy { read, .. } => read.borrow().is_some(),
        }
    }

    pub(crate) fn evicted(
        &self,
        reload: &crate::state::AssetLoader,
        store_held: &std::collections::BTreeSet<usize>,
    ) -> Option<Rc<Self>> {
        if self.result.get().is_some() && pixel_leaf_is_hot(self.read_at.get()) {
            return None;
        }
        match &self.kind {
            DeferredKind::Patched { base, paints } => match base.evicted(reload, store_held) {
                Some(base) => Some(Self::with_paints(&base, paints)),
                None if self.result.get().is_some() => Some(Self::with_paints(base, paints)),
                None => None,
            },
            DeferredKind::Composite(op) => {
                let op = op.borrow();
                let op = op.as_ref()?;
                let mut inputs = smallvec::SmallVec::new();
                let mut changed = false;
                for input in &op.inputs {
                    match input.surface.evicted(reload, store_held) {
                        Some(surface) => {
                            changed = true;
                            inputs.push(crate::surface::composite::Input {
                                surface,
                                ..input.clone()
                            });
                        }
                        None => inputs.push(input.clone()),
                    }
                }
                if !changed && self.result.get().is_none() {
                    return None;
                }
                let kind =
                    DeferredKind::Composite(RefCell::new(Some(Box::new(crate::surface::composite::Composite {
                        inputs,
                        ..(**op).clone()
                    }))));
                Some(Rc::new(Self {
                    depth: self.depth,
                    kind,
                    result: OnceCell::new(),
                    fallback: OnceCell::new(),
                    read_at: Cell::new(0),
                }))
            }
            // Rebuilding a readback result is a synchronous GPU read; the GPU snapshot ledger
            // governs these versions instead (evicting them cost 345 readbacks/s and +7 ms per
            // tick in target/macos-soak-evidence/l0-measure-6).
            DeferredKind::Lazy { .. } => None,
        }
    }

    pub(crate) fn gpu_resident_bytes(&self) -> usize {
        let mut total = 0usize;
        self.visit_gpu_leaves(&mut |_, bytes| total = total.saturating_add(bytes));
        total
    }

    pub(crate) fn visit_gpu_leaves(&self, visit: &mut impl FnMut(usize, usize)) {
        match &self.kind {
            DeferredKind::Lazy { size, read, region, .. } if read.borrow().is_some() || region.borrow().is_some() => {
                visit(
                    std::ptr::from_ref(self) as usize,
                    size.width as usize * size.height as usize * 4,
                );
            }
            DeferredKind::Patched { base, .. } => base.visit_gpu_leaves(visit),
            DeferredKind::Composite(op) => {
                if let Some(op) = op.borrow().as_ref() {
                    for input in &op.inputs {
                        input.surface.visit_gpu_leaves(visit);
                    }
                }
            }
            _ => {}
        }
    }

    pub(crate) fn lazy(size: SizeU32, read: GpuReadback, region: Option<GpuRegionRead>) -> Rc<Self> {
        Rc::new(Self {
            depth: 0,
            kind: DeferredKind::Lazy {
                size,
                read: RefCell::new(Some(read)),
                region: RefCell::new(region),
                region_result: RefCell::new(Vec::new()),
            },
            result: OnceCell::new(),
            fallback: OnceCell::new(),
            read_at: Cell::new(0),
        })
    }

    #[track_caller]
    pub(crate) fn read_region(&self, region: PixelRegion) -> Option<Result<Pixels, Diag>> {
        if self.result.get().is_some() || region.width == 0 || region.height == 0 {
            return None;
        }
        let DeferredKind::Lazy {
            region: region_read,
            region_result,
            ..
        } = &self.kind
        else {
            return None;
        };
        let read_slot = region_read.borrow();
        let read = read_slot.as_ref()?;
        if let Some((_, pixels)) = region_result.borrow().iter().find(|(cached, _)| *cached == region) {
            self.read_at.set(pixel_clock());
            return Some(Ok(pixels.share_as(HoldKind::Readback)));
        }
        if !region_result.borrow().is_empty() {
            return None;
        }
        let pixels = read(region);
        if let Ok(pixels) = &pixels {
            region_result
                .borrow_mut()
                .push((region, pixels.share_as(HoldKind::Readback)));
            self.read_at.set(pixel_clock());
        }
        Some(pixels)
    }

    pub(crate) fn with_paints(self: &Rc<Self>, paints: &[PaintPatch]) -> Rc<Self> {
        let (base, prior): (Rc<Deferred>, &[PaintPatch]) = match &self.kind {
            DeferredKind::Composite(_) | DeferredKind::Lazy { .. } => (Rc::clone(self), &[]),
            DeferredKind::Patched { base, paints: prior } => (Rc::clone(base), prior.as_slice()),
        };
        let mut merged = Vec::with_capacity(prior.len() + paints.len());
        merged.extend_from_slice(prior);
        merged.extend_from_slice(paints);
        Rc::new(Self {
            depth: base.depth,
            kind: DeferredKind::Patched { base, paints: merged },
            result: OnceCell::new(),
            fallback: OnceCell::new(),
            read_at: Cell::new(0),
        })
    }

    pub(crate) fn gpu_plan(&self) -> Option<GpuCompositePlan> {
        if self.result.get().is_some() {
            return None;
        }
        match &self.kind {
            DeferredKind::Composite(op) => op.borrow().as_deref()?.gpu_plan(&[]),
            DeferredKind::Patched { base, paints } => match &base.kind {
                DeferredKind::Composite(op) => op.borrow().as_deref()?.gpu_plan(paints),
                DeferredKind::Patched { .. } | DeferredKind::Lazy { .. } => None,
            },
            DeferredKind::Lazy { .. } => None,
        }
    }

    fn materialize(&self, kind: HoldKind) -> Result<Pixels, Diag> {
        self.read_at.set(pixel_clock());
        let result = self.materialize_inner(kind)?;
        note_pixel_read(result.as_ptr() as usize, result.bytes());
        Ok(result)
    }

    fn materialize_inner(&self, kind: HoldKind) -> Result<Pixels, Diag> {
        match &self.kind {
            DeferredKind::Composite(op) => {
                let op = op.borrow_mut().take().expect("acyclic composite");
                let started = Instant::now();
                let texture = Pixels::new_as(op.execute(), kind);
                note_composite_execute(started.elapsed());
                Ok(texture)
            }
            DeferredKind::Patched { base, paints } => {
                let mut texture = base.read_pixels(kind)?.get().clone();
                for &(paint, region) in paints {
                    paint.apply(&mut texture, region);
                }
                Ok(Pixels::new_as(texture, kind))
            }
            DeferredKind::Lazy { read, .. } => match read.borrow().as_ref() {
                Some(read) => read(),
                None => Err(
                    Diag::recoverable("gpu.surface_sink.released", yu_diag::Boundary::Platform)
                        .with_detail("the gpu surface was released before this read"),
                ),
            },
        }
    }

    pub(crate) fn release_gpu(&self) {
        if let DeferredKind::Lazy {
            read,
            region,
            region_result,
            ..
        } = &self.kind
            && self.result.get().is_some()
        {
            read.borrow_mut().take();
            region.borrow_mut().take();
            region_result.borrow_mut().clear();
        }
    }

    #[track_caller]
    pub(crate) fn read_pixels(&self, kind: HoldKind) -> Result<Pixels, Diag> {
        if let Some(hit) = self.result.get() {
            note_pixel_read(hit.as_ptr() as usize, hit.bytes());
            return Ok(hit.share_as(kind));
        }
        let made = self.materialize(kind)?;
        let _ = self.result.set(self.memo(&made));
        Ok(made)
    }

    fn memo(&self, pixels: &Pixels) -> Pixels {
        pixels.share_as(HoldKind::LiveSurface)
    }

    pub(crate) fn pixels(&self) -> &Pixels {
        if let Some(hit) = self.result.get() {
            return hit;
        }
        let size = self.size();
        match self.materialize(HoldKind::LiveSurface) {
            Ok(pixels) => self.result.get_or_init(|| self.memo(&pixels)),
            Err(diag) => {
                note_readback_failure(diag);
                self.fallback
                    .get_or_init(|| Pixels::new_as(Texture::transparent(size), HoldKind::LiveSurface))
            }
        }
    }

    pub(crate) fn size(&self) -> SizeU32 {
        if let Some(pixels) = self.result.get() {
            return SizeU32 {
                width: pixels.get().width,
                height: pixels.get().height,
            };
        }
        match &self.kind {
            DeferredKind::Composite(op) => op.borrow().as_ref().map(|op| op.size).expect("acyclic composite"),
            DeferredKind::Patched { base, .. } => base.size(),
            DeferredKind::Lazy { size, .. } => *size,
        }
    }

    fn wraps(&self, op: &Composite) -> bool {
        matches!(&self.kind, DeferredKind::Composite(slot) if slot.borrow().as_deref() == Some(op))
    }
}
