use rustc_hash::FxHashMap;
use rustc_hash::FxHashSet;
use yu_diag::Diag;
use yu_gfx::TextureRef;

use crate::core::texture::AssetIssue;
use crate::core::texture::CacheKey;
use crate::core::texture::Cached;
use crate::core::texture::Entry;
use crate::core::texture::Texture;
use crate::core::texture::TextureStore;
use crate::core::texture::code;
#[cfg(feature = "backend-wgpu")]
use crate::core::texture::live_asset_keys;
#[cfg(feature = "backend-wgpu")]
use crate::core::texture::trim_bounds_of;
use crate::core::texture::unimplemented;

impl TextureStore {
    pub fn begin_frame(&mut self) {
        self.begin_frame_inner(None);
    }

    #[cfg(feature = "backend-wgpu")]
    pub(crate) fn begin_frame_for(&mut self, frame: &yu_gfx::CompositorFrame) {
        if self.budget_bytes != 0 && self.resident_bytes > self.budget_bytes {
            let live = live_asset_keys(frame);
            self.begin_frame_with_live(&live);
        } else {
            self.begin_frame();
        }
    }

    pub fn begin_frame_with_live(&mut self, live: &FxHashSet<&[u8]>) {
        self.begin_frame_inner(Some(live));
    }

    pub(super) fn begin_frame_inner(&mut self, live: Option<&FxHashSet<&[u8]>>) {
        self.issues.clear();
        self.frame_load_attempts.clear();

        self.drain_prefetch();
        self.harvest_preloads();
        if self.budget_bytes != 0 && self.resident_bytes > self.budget_bytes {
            let empty = FxHashSet::default();
            self.enforce_budget(true, live.unwrap_or(&empty));
        } else {
            self.enforce_failed_cap();
            self.budget_warned = false;
        }
        self.fresh.clear();
    }

    pub fn resolve(&mut self, key: &[u8]) -> Result<&Texture, Diag> {
        self.ensure(key);
        let entry = Self::touched_entry(&mut self.cache, &mut self.clock, key);
        if let Ok(tex) = &entry.cached.result {
            return Ok(tex.as_ref());
        }
        let (diag, issue) = Self::failure_issue(entry, key);
        self.issues.insert((key.to_vec(), diag.code.clone()), issue);
        Err(diag)
    }

    #[cfg(feature = "backend-wgpu")]
    pub(crate) fn trim_bounds(&mut self, key: &[u8], mask: i64) -> Option<(u32, u32, u32, u32)> {
        let mask = mask & 0xf;
        let generation = self.generation(key).unwrap_or(0);
        if let Some((cached_gen, hit)) = self.trim_bounds.get(key).and_then(|by_mask| by_mask.get(&mask))
            && *cached_gen == generation
        {
            return *hit;
        }
        let bounds = match self.resolve(key) {
            Ok(tex) => trim_bounds_of(tex, mask),
            Err(_) => None,
        };
        let actual_gen = self.generation(key).unwrap_or(generation);
        self.trim_bounds
            .entry(key.to_vec())
            .or_default()
            .insert(mask, (actual_gen, bounds));
        if self.trim_bounds.len() > 512 {
            self.trim_bounds.retain(|k, _| self.cache.contains_key(k.as_slice()));
            if self.trim_bounds.len() > 512 {
                self.trim_bounds.clear();
            }
        }
        bounds
    }

    pub fn resident(&self, key: &[u8]) -> bool {
        self.cache.get(key).is_some_and(|entry| entry.cached.result.is_ok())
    }

    pub fn cached(&self, key: &[u8]) -> bool {
        self.cache.contains_key(key)
    }

    pub(super) fn retryable_failure(&self, key: &[u8]) -> bool {
        self.cache.get(key).is_some_and(|entry| {
            entry
                .cached
                .result
                .as_ref()
                .is_err_and(|diag| diag.code == code::MISSING)
        })
    }

    #[must_use]
    pub fn generation(&self, key: &[u8]) -> Option<u64> {
        self.cache.get(key).map(|entry| entry.inserted)
    }

    pub fn resolve_shared(&mut self, key: &[u8]) -> Result<std::rc::Rc<Texture>, Diag> {
        self.ensure(key);
        let entry = Self::touched_entry(&mut self.cache, &mut self.clock, key);
        if let Ok(tex) = &entry.cached.result {
            return Ok(std::rc::Rc::clone(tex));
        }
        let (diag, issue) = Self::failure_issue(entry, key);
        self.issues.insert((key.to_vec(), diag.code.clone()), issue);
        Err(diag)
    }

    pub(super) fn ensure(&mut self, key: &[u8]) {
        let retry = self.retryable_failure(key);
        if self.cache.contains_key(key) && !retry {
            return;
        }
        self.drain_prefetch();
        if self.promote_prefetch(key) {
            return;
        }
        if self.adopt_published(key) {
            return;
        }
        if retry && self.frame_load_attempts.contains(key) {
            return;
        }
        self.frame_load_attempts.insert(std::rc::Rc::from(key));
        let cached = self.load(key);
        self.insert_cached(std::rc::Rc::from(key), cached);
    }

    pub(super) fn adopt_published(&mut self, key: &[u8]) -> bool {
        if self.cache.get(key).is_some_and(|entry| entry.cached.result.is_ok()) {
            return false;
        }
        let Some(pixels) = self.resident_assets.shared(key) else {
            return false;
        };
        self.insert_cached(std::rc::Rc::from(key), Cached { result: Ok(pixels) });
        true
    }

    pub(super) fn touched_entry<'a>(
        cache: &'a mut FxHashMap<CacheKey, Entry>,
        clock: &mut u64,
        key: &[u8],
    ) -> &'a mut Entry {
        *clock = clock.wrapping_add(1);
        let used = *clock;
        let entry = cache.get_mut(key).expect("cache entry inserted above");
        entry.used = used;
        entry
    }

    pub(super) fn failure_issue(entry: &mut Entry, key: &[u8]) -> (Diag, std::rc::Rc<AssetIssue>) {
        let diag = match &entry.cached.result {
            Ok(_) => unreachable!("failure_issue is for failed entries only"),
            Err(diag) => diag.clone(),
        };
        let issue = match &entry.issue {
            Some(issue) => std::rc::Rc::clone(issue),
            None => {
                let issue = std::rc::Rc::new(AssetIssue {
                    key: key.to_vec(),
                    code: diag.code.to_string(),
                    detail: diag.detail.clone(),
                });
                entry.issue = Some(std::rc::Rc::clone(&issue));
                issue
            }
        };
        (diag, issue)
    }

    pub fn resolve_ref(&mut self, texture: &TextureRef) -> Result<&Texture, Diag> {
        match texture {
            TextureRef::Asset(key) => self.resolve(key),
            TextureRef::Movie { asset, frame } => self.resolve_movie(asset, *frame),
            TextureRef::SolidBlack1x1 => Ok(&self.solid),
            TextureRef::Offscreen(id) => Err(unimplemented(
                code::UNSUPPORTED,
                id.as_bytes().to_vec(),
                "offscreen textures come from the renderer's offscreen surface, not the asset pipeline",
            )),
            TextureRef::Snapshot(id) => Err(unimplemented(
                code::UNSUPPORTED,
                id.0.to_le_bytes().to_vec(),
                "snapshot textures: COPY timing is not evidenced; the backend does not materialize them",
            )),
            TextureRef::None => Err(unimplemented(code::UNSUPPORTED, Vec::new(), "the layer has no texture")),
        }
    }
}
