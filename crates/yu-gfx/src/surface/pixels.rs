use std::cell::RefCell;
use std::collections::BTreeMap;
use std::panic::Location;
use std::rc::Rc;
use std::rc::Weak;

use crate::surface::Texture;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Site(u32);

type SiteLabel = (&'static str, u32);

struct SiteTable {
    labels: Vec<SiteLabel>,

    ids: BTreeMap<SiteLabel, u32>,
}

thread_local! {
    static SITES: RefCell<SiteTable> = const {
        RefCell::new(SiteTable {
            labels: Vec::new(),
            ids: BTreeMap::new(),
        })
    };
}

#[track_caller]
pub fn site() -> Site {
    let caller = Location::caller();
    intern((caller.file(), caller.line()))
}

fn intern(label: SiteLabel) -> Site {
    SITES.with(|table| {
        let mut table = table.borrow_mut();
        if let Some(&id) = table.ids.get(&label) {
            return Site(id);
        }
        let id = table.labels.len() as u32;
        table.labels.push(label);
        table.ids.insert(label, id);
        Site(id)
    })
}

pub fn site_label(site: Site) -> SiteLabel {
    SITES.with(|table| table.borrow().labels[site.0 as usize])
}

pub fn in_path(file: &str, path: &str) -> bool {
    file.replace('\\', "/").contains(path)
}

pub struct Tracked {
    pub bytes: usize,

    pub tag: u64,

    holders: Vec<(Site, u32)>,
}

impl Tracked {
    fn bump(&mut self, site: Site, delta: i32) {
        match self.holders.iter_mut().find(|(held, _)| *held == site) {
            Some((_, count)) => *count = (*count as i64 + i64::from(delta)).max(0) as u32,
            None if delta > 0 => self.holders.push((site, delta as u32)),
            None => {}
        }
        self.holders.retain(|(_, count)| *count > 0);
    }

    pub fn holders(&self) -> &[(Site, u32)] {
        &self.holders
    }

    pub fn held_from(&self, path: &str) -> bool {
        self.holders.iter().any(|&(site, _)| in_path(site_label(site).0, path))
    }
}

pub struct Holder {
    pub key: usize,

    pub site: Site,
}

impl Holder {
    pub fn track(live: &mut BTreeMap<usize, Tracked>, key: usize, bytes: usize, tag: u64, site: Site) -> Self {
        live.entry(key)
            .or_insert_with(|| Tracked {
                bytes,
                tag,
                holders: Vec::new(),
            })
            .bump(site, 1);
        Self { key, site }
    }

    pub fn release(&self, live: &mut BTreeMap<usize, Tracked>) {
        let Some(entry) = live.get_mut(&self.key) else {
            return;
        };
        entry.bump(self.site, -1);
        if entry.holders.is_empty() {
            live.remove(&self.key);
        }
    }
}

pub struct SiteCount {
    pub site: Site,

    pub textures: usize,

    pub bytes: usize,
}

pub struct SiteCounts {
    pub textures: usize,

    pub bytes: usize,

    pub sites: Vec<SiteCount>,
}

pub fn summarize(live: &BTreeMap<usize, Tracked>) -> SiteCounts {
    let mut sites: BTreeMap<Site, (usize, usize)> = BTreeMap::new();
    let mut bytes = 0usize;
    let mut textures = 0usize;
    let mut seen_tags = std::collections::BTreeSet::new();
    for entry in live.values() {
        if entry.tag == 0 || seen_tags.insert(entry.tag) {
            textures += 1;
            bytes += entry.bytes;
        }
        for &(site, count) in &entry.holders {
            let slot = sites.entry(site).or_insert((0, 0));
            slot.0 += count as usize;
            slot.1 += entry.bytes;
        }
    }
    let mut sites: Vec<SiteCount> = sites
        .into_iter()
        .map(|(site, (textures, bytes))| SiteCount { site, textures, bytes })
        .collect();
    sites.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.site.cmp(&b.site)));
    SiteCounts { textures, bytes, sites }
}

pub fn held_in<'a>(live: &'a BTreeMap<usize, Tracked>, path: &'a str) -> impl Iterator<Item = (usize, usize)> + 'a {
    live.iter()
        .filter(|(_, entry)| entry.held_from(path))
        .map(|(key, entry)| (*key, entry.bytes))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PixelHolder {
    pub file: &'static str,

    pub line: u32,

    pub textures: usize,

    pub bytes: usize,
}

impl From<SiteCount> for PixelHolder {
    fn from(count: SiteCount) -> Self {
        let (file, line) = site_label(count.site);
        Self {
            file,
            line,
            textures: count.textures,
            bytes: count.bytes,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PixelRegistry {
    pub textures: usize,

    pub bytes: usize,

    pub holders: Vec<PixelHolder>,
}

impl From<SiteCounts> for PixelRegistry {
    fn from(counts: SiteCounts) -> Self {
        Self {
            textures: counts.textures,
            bytes: counts.bytes,
            holders: counts.sites.into_iter().map(PixelHolder::from).collect(),
        }
    }
}

pub(crate) struct Registry {
    pub(crate) live: BTreeMap<usize, Tracked>,
}

impl Registry {
    pub(crate) fn bytes(&self, keys: &[usize]) -> usize {
        keys.iter()
            .filter_map(|key| self.live.get(key))
            .map(|entry| entry.bytes)
            .sum()
    }
}

thread_local! {
    pub(crate) static REGISTRY: RefCell<Registry> = const { RefCell::new(Registry { live: BTreeMap::new() }) };
}

struct Guard(Holder);

impl Drop for Guard {
    fn drop(&mut self) {
        REGISTRY.with(|registry| self.0.release(&mut registry.borrow_mut().live));
    }
}

pub struct Pixels {
    holder: Guard,

    inner: Rc<Texture>,
}

#[derive(Clone)]
pub struct WeakPixels {
    inner: Weak<Texture>,
}

fn register(inner: Rc<Texture>, site: Site) -> Pixels {
    let key = Rc::as_ptr(&inner) as usize;
    let holder =
        REGISTRY.with(|registry| Holder::track(&mut registry.borrow_mut().live, key, inner.rgba.len(), 0, site));
    Pixels {
        holder: Guard(holder),
        inner,
    }
}

impl Pixels {
    #[track_caller]
    pub fn new(texture: Texture) -> Self {
        register(Rc::new(texture), site())
    }

    #[track_caller]
    pub fn share(&self) -> Self {
        register(Rc::clone(&self.inner), site())
    }

    pub fn get(&self) -> &Texture {
        &self.inner
    }

    pub fn weak(&self) -> WeakPixels {
        WeakPixels {
            inner: Rc::downgrade(&self.inner),
        }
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

    pub fn as_ptr(&self) -> *const Texture {
        Rc::as_ptr(&self.inner)
    }

    pub fn bytes(&self) -> usize {
        self.inner.rgba.len()
    }

    pub fn take_exclusive(self) -> Result<Texture, Self> {
        let holder = self.holder;
        match Rc::try_unwrap(self.inner) {
            Ok(texture) => Ok(texture),
            Err(inner) => Err(Self { holder, inner }),
        }
    }

    pub fn make_mut(&mut self) -> &mut Texture {
        if let Some(texture) = Rc::get_mut(&mut self.inner) {
            return texture;
        }
        let copied = (*self.inner).clone();
        *self = register(Rc::new(copied), self.holder.0.site);
        Rc::get_mut(&mut self.inner).expect("a fresh registration is exclusive")
    }
}

impl std::fmt::Debug for Pixels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.inner.fmt(f)
    }
}

impl WeakPixels {
    pub fn strong_count(&self) -> usize {
        self.inner.strong_count()
    }

    pub fn is_same(&self, pixels: &Pixels) -> bool {
        std::ptr::addr_eq(self.inner.as_ptr(), pixels.as_ptr())
    }

    #[track_caller]
    pub fn upgrade(&self) -> Option<Pixels> {
        Some(register(self.inner.upgrade()?, site()))
    }
}

pub fn pixel_registry() -> PixelRegistry {
    REGISTRY.with(|registry| summarize(&registry.borrow().live)).into()
}

pub fn pixel_textures_in(path: &str) -> impl Iterator<Item = usize> + '_ {
    REGISTRY
        .with(|registry| held_in(&registry.borrow().live, path).collect::<Vec<_>>())
        .into_iter()
        .map(|(key, _)| key)
}

pub fn pixel_bytes_in(path: &str) -> usize {
    REGISTRY.with(|registry| held_in(&registry.borrow().live, path).map(|(_, bytes)| bytes).sum())
}

pub fn pixel_holders_of(pixels: &Pixels) -> Vec<PixelHolder> {
    let key = Rc::as_ptr(&pixels.inner) as usize;
    REGISTRY.with(|registry| {
        registry
            .borrow()
            .live
            .get(&key)
            .into_iter()
            .flat_map(|entry| {
                entry
                    .holders()
                    .iter()
                    .map(|&(site, count)| SiteCount {
                        site,
                        textures: count as usize,
                        bytes: entry.bytes,
                    })
                    .map(PixelHolder::from)
                    .collect::<Vec<_>>()
            })
            .collect()
    })
}
