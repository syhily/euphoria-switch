use std::cell::OnceCell;
use std::cell::RefCell;
use std::rc::Rc;
use std::rc::Weak;

use yu_diag::Diag;

use crate::SizeU32;
use crate::surface::PaintPatch;
use crate::surface::PixelStorage;
use crate::surface::Texture;
use crate::surface::composite::Composite;
use crate::surface::composite::GpuCompositePlan;

const MAX_PENDING_DEPTH: u8 = 16;

#[derive(Default)]
pub struct PendingCache(RefCell<Weak<Deferred>>);

pub type GpuReadback = Rc<dyn Fn() -> Result<Rc<Texture>, Diag>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelRegion {
    pub x: u32,

    pub y: u32,

    pub width: u32,

    pub height: u32,
}

pub type GpuRegionRead = Rc<dyn Fn(PixelRegion) -> Result<Rc<Texture>, Diag>>;

thread_local! {
    static READBACK_FAILURE: RefCell<Option<Diag>> = const { RefCell::new(None) };
}

pub(crate) fn note_readback_failure(diag: Diag) {
    READBACK_FAILURE.with(|slot| *slot.borrow_mut() = Some(diag));
}

pub(crate) fn take_readback_failure() -> Option<Diag> {
    READBACK_FAILURE.with(|slot| slot.borrow_mut().take())
}

impl PendingCache {
    pub(super) fn composite_storage(&self, op: Composite, depth: u8) -> PixelStorage {
        if depth >= MAX_PENDING_DEPTH {
            return PixelStorage::Ready(Rc::new(op.execute()));
        }
        let hit = self.0.borrow().upgrade().filter(|cached| cached.wraps(&op));
        PixelStorage::Composite(hit.unwrap_or_else(|| {
            let deferred = Rc::new(Deferred {
                depth: depth + 1,
                kind: DeferredKind::Composite(RefCell::new(Some(Box::new(op)))),
                result: OnceCell::new(),
                fallback: OnceCell::new(),
            });
            self.0.replace(Rc::downgrade(&deferred));
            deferred
        }))
    }
}

pub struct Deferred {
    depth: u8,
    kind: DeferredKind,
    result: OnceCell<Rc<Texture>>,
    fallback: OnceCell<Rc<Texture>>,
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
        region_result: RefCell<Vec<(PixelRegion, Rc<Texture>)>>,
    },
}

impl Deferred {
    pub(crate) fn cpu_pixels_bytes(&self) -> usize {
        let memo = self.result.get().map_or(0, |pixels| pixels.rgba.len());
        match &self.kind {
            DeferredKind::Lazy { region_result, .. } => {
                memo + region_result
                    .borrow()
                    .iter()
                    .map(|(_, pixels)| pixels.rgba.len())
                    .sum::<usize>()
            }
            _ => memo,
        }
    }

    pub(crate) fn depth(&self) -> u8 {
        if self.result.get().is_some() { 0 } else { self.depth }
    }

    pub(crate) fn is_materialized(&self) -> bool {
        self.result.get().is_some()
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
        })
    }

    pub(crate) fn read_region(&self, region: PixelRegion) -> Option<Result<Rc<Texture>, Diag>> {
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
            return Some(Ok(Rc::clone(pixels)));
        }
        if !region_result.borrow().is_empty() {
            return None;
        }
        let pixels = read(region);
        if let Ok(pixels) = &pixels {
            region_result.borrow_mut().push((region, Rc::clone(pixels)));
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

    fn materialize(&self) -> Result<Rc<Texture>, Diag> {
        match &self.kind {
            DeferredKind::Composite(op) => {
                let op = op.borrow_mut().take().expect("acyclic composite");
                Ok(Rc::new(op.execute()))
            }
            DeferredKind::Patched { base, paints } => {
                let mut texture = (*base.read_pixels()?).clone();
                for &(paint, region) in paints {
                    paint.apply(&mut texture, region);
                }
                Ok(Rc::new(texture))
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

    pub(crate) fn read_pixels(&self) -> Result<Rc<Texture>, Diag> {
        if let Some(hit) = self.result.get() {
            return Ok(Rc::clone(hit));
        }
        let pixels = self.materialize()?;
        let _ = self.result.set(Rc::clone(&pixels));
        Ok(pixels)
    }

    pub(crate) fn pixels(&self) -> &Rc<Texture> {
        if let Some(hit) = self.result.get() {
            return hit;
        }
        let size = self.size();
        match self.materialize() {
            Ok(pixels) => self.result.get_or_init(|| pixels),
            Err(diag) => {
                note_readback_failure(diag);
                self.fallback.get_or_init(|| Rc::new(Texture::transparent(size)))
            }
        }
    }

    pub(crate) fn size(&self) -> SizeU32 {
        if let Some(pixels) = self.result.get() {
            return SizeU32 {
                width: pixels.width,
                height: pixels.height,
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
