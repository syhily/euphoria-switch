use rustc_hash::FxHashMap;
use rustc_hash::FxHashSet;
use yu_diag::Diag;
use yu_gfx::HoldKind;
use yu_gfx::TextureRef;

use crate::core::texture::AssetIssue;
use crate::core::texture::CacheKey;
use crate::core::texture::Cached;
use crate::core::texture::Entry;
use crate::core::texture::MISSING;
use crate::core::texture::Texture;
use crate::core::texture::TextureStore;
use crate::core::texture::UNSUPPORTED;
#[cfg(feature = "backend-wgpu")]
use crate::core::texture::live_asset_keys;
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
        self.residency.frame_touches.clear();
        self.residency.frame_touch_bytes = 0;
        self.residency.frame = self.residency.frame.wrapping_add(1);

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
        self.touch(key);
        let frame = self.residency.frame;
        self.ensure(key);
        let entry = Self::touched_entry(&mut self.cache, &mut self.clock, frame, key);
        if let Ok(tex) = &entry.cached.result {
            return Ok(tex.get());
        }
        let (diag, issue) = Self::failure_issue(entry, key);
        self.issues.insert((key.to_vec(), diag.code.clone()), issue);
        Err(diag)
    }

    pub fn resident(&self, key: &[u8]) -> bool {
        self.cache.get(key).is_some_and(|entry| entry.cached.result.is_ok())
    }

    pub fn cached(&self, key: &[u8]) -> bool {
        self.cache.contains_key(key)
    }

    pub(super) fn retryable_failure(&self, key: &[u8]) -> bool {
        self.cache
            .get(key)
            .is_some_and(|entry| entry.cached.result.as_ref().is_err_and(|diag| diag.code == MISSING))
    }

    #[must_use]
    pub fn generation(&self, key: &[u8]) -> Option<u64> {
        self.cache.get(key).map(|entry| entry.inserted)
    }

    #[track_caller]
    pub fn resolve_shared(&mut self, key: &[u8], kind: HoldKind) -> Result<yu_gfx::Pixels, Diag> {
        self.touch(key);
        let frame = self.residency.frame;
        self.ensure(key);
        let entry = Self::touched_entry(&mut self.cache, &mut self.clock, frame, key);
        if let Ok(tex) = &entry.cached.result {
            return Ok(tex.share_as(kind));
        }
        let (diag, issue) = Self::failure_issue(entry, key);
        self.issues.insert((key.to_vec(), diag.code.clone()), issue);
        Err(diag)
    }

    fn touch(&mut self, key: &[u8]) {
        if !self.residency.frame_touches.contains(key) {
            self.residency.frame_touches.insert(std::rc::Rc::from(key));
            if let Some(entry) = self.cache.get(key) {
                self.residency.frame_touch_bytes = self.residency.frame_touch_bytes.saturating_add(entry.bytes);
            }
        }
    }

    pub(super) fn ensure(&mut self, key: &[u8]) {
        let retry = self.retryable_failure(key);
        if self.cache.contains_key(key) && !retry {
            self.residency.resolve_hits += 1;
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
        self.residency.adoptions += 1;
        self.insert_cached(
            std::rc::Rc::from(key),
            Cached {
                result: Ok(pixels.share_as(HoldKind::Cache)),
            },
        );
        true
    }

    pub(super) fn touched_entry<'a>(
        cache: &'a mut FxHashMap<CacheKey, Entry>,
        clock: &mut u64,
        frame: u64,
        key: &[u8],
    ) -> &'a mut Entry {
        *clock = clock.wrapping_add(1);
        let used = *clock;
        let entry = cache.get_mut(key).expect("cache entry inserted above");
        entry.used = used;
        entry.touched_frame = frame;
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
                UNSUPPORTED,
                id.as_bytes().to_vec(),
                "offscreen textures come from the renderer's offscreen surface, not the asset pipeline",
            )),
            TextureRef::Snapshot(id) => Err(unimplemented(
                UNSUPPORTED,
                id.0.to_le_bytes().to_vec(),
                "snapshot textures: COPY timing is not evidenced; the backend does not materialize them",
            )),
            TextureRef::None => Err(unimplemented(UNSUPPORTED, Vec::new(), "the layer has no texture")),
        }
    }
}
