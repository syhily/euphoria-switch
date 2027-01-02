use std::cell::RefCell;
use std::collections::BTreeMap;
use std::panic::Location;
use std::rc::Rc;
use std::rc::Weak;

use crate::surface::Texture;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Site(u32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HoldKind {
    Cache,

    Snapshot,

    LiveSurface,

    #[default]
    Transient,

    Readback,
}

impl HoldKind {
    pub const ALL: [HoldKind; 5] = [
        HoldKind::Cache,
        HoldKind::Snapshot,
        HoldKind::LiveSurface,
        HoldKind::Transient,
        HoldKind::Readback,
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KindCount {
    pub kind: HoldKind,

    pub textures: usize,

    pub bytes: usize,
}

type SiteLabel = (&'static str, u32);

struct SiteTable {
    labels: Vec<SiteLabel>,

    kinds: Vec<HoldKind>,

    ids: BTreeMap<SiteLabel, u32>,
}

thread_local! {
    static SITES: RefCell<SiteTable> = const {
        RefCell::new(SiteTable {
            labels: Vec::new(),
            kinds: Vec::new(),
            ids: BTreeMap::new(),
        })
    };
}

#[track_caller]
pub fn site(kind: HoldKind) -> Site {
    let caller = Location::caller();
    intern((caller.file(), caller.line()), kind)
}

fn intern(label: SiteLabel, kind: HoldKind) -> Site {
    SITES.with(|table| {
        let mut table = table.borrow_mut();
        if let Some(&id) = table.ids.get(&label) {
            assert_eq!(
                table.kinds[id as usize], kind,
                "{}:{} shares once as {:?} and once as {kind:?}",
                label.0, label.1, table.kinds[id as usize]
            );
            return Site(id);
        }
        let id = table.labels.len() as u32;
        table.labels.push(label);
        table.kinds.push(kind);
        table.ids.insert(label, id);
        Site(id)
    })
}

pub fn site_label(site: Site) -> SiteLabel {
    SITES.with(|table| table.borrow().labels[site.0 as usize])
}

pub fn site_kind(site: Site) -> HoldKind {
    SITES.with(|table| table.borrow().kinds[site.0 as usize])
}

pub fn in_path(file: &str, path: &str) -> bool {
    file.replace('\\', "/").contains(path)
}

const DETACHED: usize = usize::MAX;

pub struct Tracked<T: ?Sized> {
    pub bytes: usize,

    pub tag: u64,

    holders: Vec<(Site, u32)>,

    #[cfg(debug_assertions)]
    weak: Weak<T>,
}

impl<T: ?Sized> Tracked<T> {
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

    pub fn has_holder(&self, kind: HoldKind) -> bool {
        self.holders.iter().any(|&(site, _)| site_kind(site) == kind)
    }

    pub fn kinds(&self) -> [bool; 5] {
        let mut kinds = [false; 5];
        for &(site, _) in &self.holders {
            kinds[site_kind(site) as usize] = true;
        }
        kinds
    }

    #[cfg(debug_assertions)]
    fn heal_weak(&mut self, inner: &Rc<T>) {
        if self.weak.strong_count() == 0 {
            self.weak = Rc::downgrade(inner);
        }
    }

    #[cfg(debug_assertions)]
    fn verify(&self, what: &str, key: usize) -> u64 {
        let registered: u64 = self.holders.iter().map(|(_, count)| u64::from(*count)).sum();
        if self.weak.strong_count() == 0 {
            return registered;
        }
        let strong = self.weak.strong_count() as u64;
        let sites: Vec<String> = self
            .holders
            .iter()
            .map(|&(site, count)| {
                let (file, line) = site_label(site);
                format!("{file}:{line} x{count}")
            })
            .collect();
        assert!(
            strong == registered,
            "{what} registry: texture {key} (tag {}) has {strong} strong handles but {registered} registered: {sites:?}",
            self.tag
        );
        registered
    }
}

pub struct Holder {
    pub key: usize,

    pub site: Site,
}

impl Holder {
    pub fn track<T: ?Sized>(
        ledger: &mut BTreeMap<usize, Tracked<T>>,
        key: usize,
        bytes: usize,
        tag: u64,
        site: Site,
        inner: &Rc<T>,
    ) -> Self {
        let entry = ledger.entry(key).or_insert_with(|| Tracked {
            bytes,
            tag,
            holders: Vec::new(),
            #[cfg(debug_assertions)]
            weak: Rc::downgrade(inner),
        });
        #[cfg(debug_assertions)]
        entry.heal_weak(inner);
        entry.bump(site, 1);
        Self { key, site }
    }

    pub fn detached(site: Site) -> Self {
        Self { key: DETACHED, site }
    }

    pub fn release<T: ?Sized>(&self, ledger: &mut BTreeMap<usize, Tracked<T>>) {
        let Some(entry) = ledger.get_mut(&self.key) else {
            return;
        };
        entry.bump(self.site, -1);
        if entry.holders.is_empty() {
            ledger.remove(&self.key);
        }
    }
}

#[derive(Default)]
pub struct HandleLedger<T: ?Sized> {
    pub live: BTreeMap<usize, Tracked<T>>,

    pub handles: u64,
}

impl<T: Sized> HandleLedger<T> {
    pub fn track(&mut self, holder: &Holder) {
        if holder.key != DETACHED {
            self.handles += 1;
        }
    }

    pub fn release(&mut self, holder: &Holder) {
        if holder.key != DETACHED {
            self.handles = self.handles.saturating_sub(1);
        }
        holder.release(&mut self.live);
    }

    #[cfg(debug_assertions)]
    fn park_weak(&mut self, key: usize) {
        if let Some(entry) = self.live.get_mut(&key) {
            entry.weak = Weak::new();
        }
    }

    #[cfg(debug_assertions)]
    fn unpark_weak(&mut self, key: usize, inner: &Rc<T>) {
        if let Some(entry) = self.live.get_mut(&key) {
            entry.heal_weak(inner);
        }
    }

    #[cfg(not(debug_assertions))]
    fn park_weak(&mut self, _: usize) {}

    #[cfg(not(debug_assertions))]
    fn unpark_weak(&mut self, _: usize, _: &Rc<T>) {}

    #[cfg(debug_assertions)]
    pub fn verify(&self, what: &str) {
        let counted: u64 = self.live.iter().map(|(key, entry)| entry.verify(what, *key)).sum();
        assert_eq!(
            counted, self.handles,
            "{what} registry: {counted} registered handles but {} tracked",
            self.handles
        );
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

    pub by_kind: [KindCount; 5],
}

pub fn summarize<T: ?Sized>(live: &BTreeMap<usize, Tracked<T>>) -> SiteCounts {
    let mut sites: BTreeMap<Site, (usize, usize)> = BTreeMap::new();
    let mut by_kind = [(0usize, 0usize); 5];
    let mut bytes = 0usize;
    let mut textures = 0usize;
    let mut seen_tags = std::collections::BTreeSet::new();
    for entry in live.values() {
        let fresh = seen_tags.insert(entry.tag);
        if entry.tag == 0 || fresh {
            textures += 1;
            bytes += entry.bytes;
            for (slot, held) in by_kind.iter_mut().zip(entry.kinds()) {
                if held {
                    slot.0 += 1;
                    slot.1 += entry.bytes;
                }
            }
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
    SiteCounts {
        textures,
        bytes,
        sites,
        by_kind: std::array::from_fn(|index| KindCount {
            kind: HoldKind::ALL[index],
            textures: by_kind[index].0,
            bytes: by_kind[index].1,
        }),
    }
}

pub fn held_in<'a, T: ?Sized>(ledger: &'a HandleLedger<T>, path: &'a str) -> impl Iterator<Item = (usize, usize)> + 'a {
    ledger
        .live
        .iter()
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

    pub by_kind: [KindCount; 5],
}

impl From<SiteCounts> for PixelRegistry {
    fn from(counts: SiteCounts) -> Self {
        Self {
            textures: counts.textures,
            bytes: counts.bytes,
            holders: counts.sites.into_iter().map(PixelHolder::from).collect(),
            by_kind: counts.by_kind,
        }
    }
}

impl PixelRegistry {
    pub fn kind_bytes(&self, kind: HoldKind) -> usize {
        self.by_kind
            .iter()
            .find(|count| count.kind == kind)
            .map_or(0, |count| count.bytes)
    }
}

pub struct Registry {
    pub(crate) ledger: HandleLedger<Texture>,
}

impl Registry {
    pub(crate) fn bytes(&self, keys: &[usize]) -> usize {
        keys.iter()
            .filter_map(|key| self.ledger.live.get(key))
            .map(|entry| entry.bytes)
            .sum()
    }
}

thread_local! {
    pub(crate) static REGISTRY: RefCell<Registry> = const { RefCell::new(Registry { ledger: HandleLedger { live: BTreeMap::new(), handles: 0 } }) };
}

struct Guard(Holder);

impl Drop for Guard {
    fn drop(&mut self) {
        REGISTRY.with(|registry| registry.borrow_mut().ledger.release(&self.0));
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
    let holder = REGISTRY.with(|registry| {
        let registry = &mut registry.borrow_mut().ledger;
        let holder = Holder::track(&mut registry.live, key, inner.rgba.len(), 0, site, &inner);
        registry.track(&holder);
        holder
    });
    Pixels {
        holder: Guard(holder),
        inner,
    }
}

impl Pixels {
    #[track_caller]
    pub fn new(texture: Texture) -> Self {
        Self::new_as(texture, HoldKind::Transient)
    }

    #[track_caller]
    pub fn new_as(texture: Texture, kind: HoldKind) -> Self {
        register(Rc::new(texture), site(kind))
    }

    #[track_caller]
    pub fn share(&self) -> Self {
        self.share_as(HoldKind::Transient)
    }

    #[track_caller]
    pub fn share_as(&self, kind: HoldKind) -> Self {
        register(Rc::clone(&self.inner), site(kind))
    }

    pub fn has_holder(&self, kind: HoldKind) -> bool {
        let key = Rc::as_ptr(&self.inner) as usize;
        REGISTRY.with(|registry| {
            registry
                .borrow()
                .ledger
                .live
                .get(&key)
                .is_some_and(|entry| entry.has_holder(kind))
        })
    }

    pub fn is_evictable(&self) -> bool {
        !self.has_holder(HoldKind::LiveSurface)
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
        let key = Rc::as_ptr(&self.inner) as usize;
        REGISTRY.with(|registry| registry.borrow_mut().ledger.park_weak(key));
        if let Some(texture) = Rc::get_mut(&mut self.inner) {
            return texture;
        }
        REGISTRY.with(|registry| registry.borrow_mut().ledger.unpark_weak(key, &self.inner));
        let copied = (*self.inner).clone();
        *self = register(Rc::new(copied), self.holder.0.site);
        let key = Rc::as_ptr(&self.inner) as usize;
        REGISTRY.with(|registry| registry.borrow_mut().ledger.park_weak(key));
        Rc::get_mut(&mut self.inner).expect("a fresh registration is exclusive")
    }
}

impl std::fmt::Debug for Pixels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.inner.fmt(f)
    }
}

#[cfg(feature = "test-support")]
pub fn leak_strong_handle(pixels: &Pixels) -> Pixels {
    Pixels {
        holder: Guard(Holder::detached(pixels.holder.0.site)),
        inner: Rc::clone(&pixels.inner),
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
        self.upgrade_as(HoldKind::Transient)
    }

    #[track_caller]
    pub fn upgrade_as(&self, kind: HoldKind) -> Option<Pixels> {
        Some(register(self.inner.upgrade()?, site(kind)))
    }
}

pub fn pixel_registry() -> PixelRegistry {
    REGISTRY
        .with(|registry| {
            let registry = registry.borrow();
            #[cfg(debug_assertions)]
            registry.ledger.verify("decoded pixel");
            summarize(&registry.ledger.live)
        })
        .into()
}

pub fn pixel_textures_in(path: &str) -> impl Iterator<Item = usize> + '_ {
    REGISTRY
        .with(|registry| held_in(&registry.borrow().ledger, path).collect::<Vec<_>>())
        .into_iter()
        .map(|(key, _)| key)
}

pub fn pixel_bytes_in(path: &str) -> usize {
    REGISTRY.with(|registry| held_in(&registry.borrow().ledger, path).map(|(_, bytes)| bytes).sum())
}

pub fn pixel_holders_of(pixels: &Pixels) -> Vec<PixelHolder> {
    let key = Rc::as_ptr(&pixels.inner) as usize;
    REGISTRY.with(|registry| {
        registry
            .borrow()
            .ledger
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
