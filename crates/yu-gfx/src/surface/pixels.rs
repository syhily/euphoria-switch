use std::cell::RefCell;
use std::collections::BTreeMap;
use std::panic::Location;
use std::rc::Rc;
use std::rc::Weak;

use crate::surface::Texture;

type Site = (&'static str, u32);

pub(crate) struct LivePixels {
    pub(crate) bytes: usize,

    pub(crate) holders: BTreeMap<Site, u32>,
}

pub(crate) struct Registry {
    pub(crate) live: BTreeMap<usize, LivePixels>,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PixelHolder {
    pub file: &'static str,

    pub line: u32,

    pub textures: usize,

    pub bytes: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PixelRegistry {
    pub textures: usize,

    pub bytes: usize,

    pub holders: Vec<PixelHolder>,
}

struct Holder {
    key: usize,

    site: Site,
}

impl Drop for Holder {
    fn drop(&mut self) {
        REGISTRY.with(|registry| {
            let registry = &mut registry.borrow_mut().live;
            let Some(entry) = registry.get_mut(&self.key) else {
                return;
            };
            if let Some(count) = entry.holders.get_mut(&self.site) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    entry.holders.remove(&self.site);
                }
            }
            if entry.holders.is_empty() {
                registry.remove(&self.key);
            }
        });
    }
}

pub struct Pixels {
    holder: Holder,

    inner: Rc<Texture>,
}

#[derive(Clone)]
pub struct WeakPixels {
    inner: Weak<Texture>,
}

#[track_caller]
fn site() -> Site {
    let caller = Location::caller();
    (caller.file(), caller.line())
}

fn register(inner: Rc<Texture>, site: Site) -> Pixels {
    let bytes = inner.rgba.len();
    let key = Rc::as_ptr(&inner) as usize;
    REGISTRY.with(|registry| {
        let registry = &mut registry.borrow_mut().live;
        let entry = registry.entry(key).or_insert_with(|| LivePixels {
            bytes,
            holders: BTreeMap::new(),
        });
        *entry.holders.entry(site).or_insert(0) += 1;
    });
    Pixels {
        inner,
        holder: Holder { key, site },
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
            Err(inner) => Err(Self { inner, holder }),
        }
    }

    pub fn make_mut(&mut self) -> &mut Texture {
        if let Some(texture) = Rc::get_mut(&mut self.inner) {
            return texture;
        }
        let copied = (*self.inner).clone();
        *self = register(Rc::new(copied), self.holder.site);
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
    let mut holders: BTreeMap<Site, (usize, usize)> = BTreeMap::new();
    let mut bytes = 0usize;
    REGISTRY.with(|registry| {
        for entry in registry.borrow().live.values() {
            bytes += entry.bytes;
            for (site, count) in &entry.holders {
                let slot = holders.entry(*site).or_insert((0, 0));
                slot.0 += *count as usize;
                slot.1 += entry.bytes;
            }
        }
    });
    let mut holders: Vec<PixelHolder> = holders
        .into_iter()
        .map(|((file, line), (textures, bytes))| PixelHolder {
            file,
            line,
            textures,
            bytes,
        })
        .collect();
    holders.sort_by(|a, b| {
        b.bytes
            .cmp(&a.bytes)
            .then_with(|| a.file.cmp(b.file))
            .then(a.line.cmp(&b.line))
    });
    let textures = REGISTRY.with(|registry| registry.borrow().live.len());
    PixelRegistry {
        textures,
        bytes,
        holders,
    }
}

fn in_path(file: &str, path: &str) -> bool {
    file.replace('\\', "/").contains(path)
}

pub fn pixel_textures_in(path: &str) -> impl Iterator<Item = usize> + '_ {
    REGISTRY
        .with(|registry| {
            registry
                .borrow()
                .live
                .iter()
                .filter(|(_, entry)| entry.holders.keys().any(|(file, _)| in_path(file, path)))
                .map(|(key, _)| *key)
                .collect::<Vec<_>>()
        })
        .into_iter()
}

pub fn pixel_bytes_in(path: &str) -> usize {
    REGISTRY.with(|registry| {
        registry
            .borrow()
            .live
            .values()
            .filter(|entry| entry.holders.keys().any(|(file, _)| in_path(file, path)))
            .map(|entry| entry.bytes)
            .sum()
    })
}

pub fn pixel_holders_of(pixels: &Pixels) -> Vec<PixelHolder> {
    let key = Rc::as_ptr(&pixels.inner) as usize;
    let mut holders: Vec<PixelHolder> = REGISTRY.with(|registry| {
        registry
            .borrow()
            .live
            .get(&key)
            .into_iter()
            .flat_map(|entry| {
                entry.holders.iter().map(|((file, line), count)| PixelHolder {
                    file,
                    line: *line,
                    textures: *count as usize,
                    bytes: entry.bytes,
                })
            })
            .collect()
    });
    holders.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.line.cmp(&b.line)));
    holders
}
