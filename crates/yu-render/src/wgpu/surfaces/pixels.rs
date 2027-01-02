use std::cell::RefCell;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::ops::Deref;
use std::rc::Rc;
use std::rc::Weak;

use yu_gfx::HandleLedger;
use yu_gfx::HoldKind;
use yu_gfx::Holder;
use yu_gfx::HolderKey;
use yu_gfx::KindCount;
use yu_gfx::PixelHolder;
use yu_gfx::SiteCount;
use yu_gfx::SiteCounts;
use yu_gfx::Tracked;
use yu_gfx::held_in;
use yu_gfx::site;
use yu_gfx::summarize;

use crate::wgpu::surfaces::TexRef;

pub type GpuPixelHolder = PixelHolder;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GpuPixelRegistry {
    pub textures: usize,

    pub bytes: usize,

    pub holders: Vec<GpuPixelHolder>,

    pub by_kind: [KindCount; 5],
}

impl From<SiteCounts> for GpuPixelRegistry {
    fn from(counts: SiteCounts) -> Self {
        Self {
            textures: counts.textures,
            bytes: counts.bytes,
            holders: counts.sites.into_iter().map(GpuPixelHolder::from).collect(),
            by_kind: counts.by_kind,
        }
    }
}

impl GpuPixelRegistry {
    #[cfg(debug_assertions)]
    pub fn assert_released(&self, what: &str, kind: HoldKind) {
        let held: Vec<&GpuPixelHolder> = self.holders.iter().filter(|holder| holder.kind == kind).collect();
        assert!(
            held.is_empty(),
            "{what} registry: {} {kind:?} handle(s) survived the frame: {held:?}",
            held.len()
        );
    }

    pub fn kind_bytes(&self, kind: HoldKind) -> usize {
        self.by_kind
            .iter()
            .find(|count| count.kind == kind)
            .map_or(0, |count| count.bytes)
    }
}

struct Registry {
    ledger: HandleLedger<TexRef>,
}

thread_local! {
    static REGISTRY: RefCell<Registry> = const {
        RefCell::new(Registry {
            ledger: HandleLedger {
                live: BTreeMap::new(),
                handles: 0,
            },
        })
    };
}

struct Guard(Holder);

impl Drop for Guard {
    fn drop(&mut self) {
        REGISTRY.with(|registry| registry.borrow_mut().ledger.release(&self.0));
    }
}

pub struct GpuPixels {
    holder: Guard,

    inner: Rc<TexRef>,
}

#[derive(Clone)]
pub struct WeakGpuPixels {
    inner: Weak<TexRef>,
}

fn register(inner: Rc<TexRef>, site: HolderKey) -> GpuPixels {
    let key = Rc::as_ptr(&inner) as usize;
    let holder = REGISTRY.with(|registry| {
        let ledger = &mut registry.borrow_mut().ledger;
        let holder = Holder::track(&mut ledger.live, key, inner.bytes(), inner.id, site, &inner);
        ledger.track(&holder);
        holder
    });
    GpuPixels {
        holder: Guard(holder),
        inner,
    }
}

impl GpuPixels {
    #[track_caller]
    pub fn new(tex: TexRef) -> Self {
        Self::new_as(tex, HoldKind::Transient)
    }

    #[track_caller]
    pub fn new_as(tex: TexRef, kind: HoldKind) -> Self {
        register(Rc::new(tex), (site(), kind))
    }

    #[track_caller]
    pub fn share(&self) -> Self {
        self.share_as(HoldKind::Transient)
    }

    #[track_caller]
    pub fn share_as(&self, kind: HoldKind) -> Self {
        register(Rc::clone(&self.inner), (site(), kind))
    }

    pub fn get(&self) -> &TexRef {
        &self.inner
    }

    pub fn weak(&self) -> WeakGpuPixels {
        WeakGpuPixels {
            inner: Rc::downgrade(&self.inner),
        }
    }

    pub fn id(&self) -> u64 {
        self.inner.id
    }

    pub fn strong_count(&self) -> usize {
        Rc::strong_count(&self.inner)
    }

    pub fn is_exclusive(&self) -> bool {
        Rc::strong_count(&self.inner) == 1
    }

    pub fn ptr_eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }

    pub fn take_exclusive(self) -> Result<TexRef, Self> {
        let holder = self.holder;
        match Rc::try_unwrap(self.inner) {
            Ok(tex) => Ok(tex),
            Err(inner) => Err(Self { holder, inner }),
        }
    }
}

impl Deref for GpuPixels {
    type Target = TexRef;

    fn deref(&self) -> &TexRef {
        &self.inner
    }
}

impl std::fmt::Debug for GpuPixels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuPixels").field("id", &self.inner.id).finish()
    }
}

#[cfg(feature = "test-support")]
pub fn leak_strong_handle(pixels: &GpuPixels) -> GpuPixels {
    GpuPixels {
        holder: Guard(Holder::detached(pixels.holder.0.site)),
        inner: Rc::clone(&pixels.inner),
    }
}

impl WeakGpuPixels {
    pub fn strong_count(&self) -> usize {
        self.inner.strong_count()
    }

    #[track_caller]
    pub fn upgrade(&self) -> Option<GpuPixels> {
        self.upgrade_as(HoldKind::Transient)
    }

    #[track_caller]
    pub fn upgrade_as(&self, kind: HoldKind) -> Option<GpuPixels> {
        Some(register(self.inner.upgrade()?, (site(), kind)))
    }
}

fn holders_of(entry: &Tracked<TexRef>) -> impl Iterator<Item = GpuPixelHolder> + '_ {
    entry
        .holders()
        .iter()
        .map(|&(site, count)| SiteCount {
            site,
            textures: count as usize,
            bytes: entry.bytes,
        })
        .map(GpuPixelHolder::from)
}

#[cfg(debug_assertions)]
pub fn assert_transient_released() {
    gpu_pixel_registry().assert_released("gpu texture", HoldKind::Transient);
}

pub fn gpu_pixel_registry() -> GpuPixelRegistry {
    REGISTRY
        .with(|registry| {
            let registry = registry.borrow();
            #[cfg(debug_assertions)]
            registry.ledger.verify("gpu texture");
            summarize(&registry.ledger.live)
        })
        .into()
}

pub fn gpu_pixel_registry_by_id() -> BTreeMap<u64, Vec<GpuPixelHolder>> {
    REGISTRY.with(|registry| {
        let mut by_id: BTreeMap<u64, Vec<GpuPixelHolder>> = BTreeMap::new();
        for entry in registry.borrow().ledger.live.values() {
            by_id.entry(entry.tag).or_default().extend(holders_of(entry));
        }
        by_id
    })
}

pub fn gpu_pixel_live_ids() -> BTreeSet<u64> {
    gpu_pixel_registry_by_id().into_keys().collect()
}

pub fn gpu_pixel_holders_of(pixels: &GpuPixels) -> Vec<GpuPixelHolder> {
    gpu_pixel_holders_by_id(pixels.inner.id)
}

pub fn gpu_pixel_holders_by_id(id: u64) -> Vec<GpuPixelHolder> {
    REGISTRY.with(|registry| {
        registry
            .borrow()
            .ledger
            .live
            .values()
            .filter(|entry| entry.tag == id)
            .flat_map(holders_of)
            .collect()
    })
}

pub fn gpu_pixel_bytes_in(path: &str) -> usize {
    REGISTRY.with(|registry| held_in(&registry.borrow().ledger, path).map(|(_, bytes)| bytes).sum())
}

pub fn gpu_pixel_held_in(path: &str) -> (usize, usize) {
    REGISTRY.with(|registry| {
        held_in(&registry.borrow().ledger, path)
            .fold((0usize, 0usize), |(count, bytes), (_, held)| (count + 1, bytes + held))
    })
}
