use std::cell::RefCell;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::ops::Deref;
use std::rc::Rc;
use std::rc::Weak;

use yu_gfx::Holder;
use yu_gfx::PixelHolder;
use yu_gfx::Site;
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
}

impl From<SiteCounts> for GpuPixelRegistry {
    fn from(counts: SiteCounts) -> Self {
        Self {
            textures: counts.textures,
            bytes: counts.bytes,
            holders: counts.sites.into_iter().map(GpuPixelHolder::from).collect(),
        }
    }
}

struct Registry {
    live: BTreeMap<usize, Tracked>,
}

thread_local! {
    static REGISTRY: RefCell<Registry> = const { RefCell::new(Registry { live: BTreeMap::new() }) };
}

struct Guard(Holder);

impl Drop for Guard {
    fn drop(&mut self) {
        REGISTRY.with(|registry| self.0.release(&mut registry.borrow_mut().live));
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

fn register(inner: Rc<TexRef>, site: Site) -> GpuPixels {
    let key = Rc::as_ptr(&inner) as usize;
    let holder =
        REGISTRY.with(|registry| Holder::track(&mut registry.borrow_mut().live, key, inner.bytes(), inner.id, site));
    GpuPixels {
        holder: Guard(holder),
        inner,
    }
}

impl GpuPixels {
    #[track_caller]
    pub fn new(tex: TexRef) -> Self {
        register(Rc::new(tex), site())
    }

    #[track_caller]
    pub fn share(&self) -> Self {
        register(Rc::clone(&self.inner), site())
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

impl WeakGpuPixels {
    pub fn strong_count(&self) -> usize {
        self.inner.strong_count()
    }

    #[track_caller]
    pub fn upgrade(&self) -> Option<GpuPixels> {
        Some(register(self.inner.upgrade()?, site()))
    }
}

pub fn gpu_pixel_registry() -> GpuPixelRegistry {
    REGISTRY.with(|registry| summarize(&registry.borrow().live)).into()
}

pub fn gpu_pixel_holders_of(pixels: &GpuPixels) -> Vec<GpuPixelHolder> {
    gpu_pixel_holders_by_id(pixels.inner.id)
}

fn holders_of(entry: &Tracked) -> impl Iterator<Item = GpuPixelHolder> + '_ {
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

pub fn gpu_pixel_registry_by_id() -> BTreeMap<u64, Vec<GpuPixelHolder>> {
    REGISTRY.with(|registry| {
        let mut by_id: BTreeMap<u64, Vec<GpuPixelHolder>> = BTreeMap::new();
        for entry in registry.borrow().live.values() {
            by_id.entry(entry.tag).or_default().extend(holders_of(entry));
        }
        by_id
    })
}

pub fn gpu_pixel_live_ids() -> BTreeSet<u64> {
    gpu_pixel_registry_by_id().into_keys().collect()
}

pub fn gpu_pixel_holders_by_id(id: u64) -> Vec<GpuPixelHolder> {
    REGISTRY.with(|registry| {
        registry
            .borrow()
            .live
            .values()
            .filter(|entry| entry.tag == id)
            .flat_map(holders_of)
            .collect()
    })
}

pub fn gpu_pixel_bytes_in(path: &str) -> usize {
    REGISTRY.with(|registry| held_in(&registry.borrow().live, path).map(|(_, bytes)| bytes).sum())
}

pub fn gpu_pixel_held_in(path: &str) -> (usize, usize) {
    REGISTRY.with(|registry| {
        held_in(&registry.borrow().live, path)
            .fold((0usize, 0usize), |(count, bytes), (_, held)| (count + 1, bytes + held))
    })
}
