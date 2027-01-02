mod lookup;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_gfx::HoldKind;

use crate::core::texture::ALPHA_HEADER_BYTES;
use crate::core::texture::AssetIssue;
use crate::core::texture::Cached;
use crate::core::texture::DECODE;
use crate::core::texture::MISSING;
use crate::core::texture::Texture;
use crate::core::texture::TextureStore;
use crate::core::texture::decode_asset;
use crate::core::texture::display_bytes;
use crate::core::texture::source_has_alpha_channel;

impl TextureStore {
    pub(crate) fn set_alpha_channel(&mut self, key: &[u8], present: bool) {
        self.resident_assets.set_alpha_channel(std::rc::Rc::from(key), present);
        if let Some(entry) = self.cache.get_mut(key) {
            entry.alpha_channel = present;
        }
    }
    pub fn has_alpha_channel(&self, key: &[u8]) -> bool {
        self.resident_assets.has_alpha_channel(key)
    }
    #[cfg(feature = "backend-wgpu")]
    pub(crate) fn resolved_alpha_channel(&mut self, key: &[u8]) -> bool {
        self.ensure(key);
        self.has_alpha_channel(key)
    }
    #[track_caller]
    pub fn load_shared(&mut self, key: &[u8], kind: HoldKind) -> Option<yu_gfx::Pixels> {
        self.resolve_shared(key, kind).ok()
    }
    pub fn insert_rgba_with_alpha_channel(
        &mut self,
        key: &[u8],
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    ) -> Option<Vec<u8>> {
        let spare = self.insert_rgba(key, width, height, rgba);
        self.set_alpha_channel(key, true);
        spare
    }
    pub fn insert_rgba(&mut self, key: &[u8], width: u32, height: u32, rgba: Vec<u8>) -> Option<Vec<u8>> {
        debug_assert_eq!(rgba.len(), width as usize * height as usize * 4);
        let spare = self.take_rgba_vec(key);
        self.set_alpha_channel(key, false);
        let texture = yu_gfx::Pixels::new_as(Texture { width, height, rgba }, HoldKind::Cache);
        let key: std::rc::Rc<[u8]> = std::rc::Rc::from(key);
        let cached = Cached { result: Ok(texture) };
        self.insert_cached(key, cached);
        spare
    }
    pub(crate) fn take_rgba_vec(&mut self, key: &[u8]) -> Option<Vec<u8>> {
        let entry = self.cache.get_mut(key)?;
        let slot = match &mut entry.cached.result {
            Ok(rc) => rc,
            Err(_) => return None,
        };
        let old = std::mem::replace(
            slot,
            yu_gfx::Pixels::new_as(Texture::solid_black_1x1(), HoldKind::Cache),
        );
        match old.take_exclusive() {
            Ok(texture) => Some(texture.rgba),
            Err(old) => {
                *slot = old;
                None
            }
        }
    }
    pub fn issues(&self) -> Vec<AssetIssue> {
        let mut out: Vec<AssetIssue> = self.issues.values().map(|issue| (**issue).clone()).collect();
        out.sort_by(|a, b| {
            a.key
                .cmp(&b.key)
                .then_with(|| a.code.cmp(&b.code))
                .then_with(|| a.detail.cmp(&b.detail))
        });
        out
    }
    pub fn decoded_count(&self) -> u64 {
        self.decoded
    }
    pub(crate) fn load(&mut self, key: &[u8]) -> Cached {
        self.load_inner(key)
    }
    pub(crate) fn read_source(&mut self, key: &[u8]) -> Result<Vec<u8>, Cached> {
        let lookup = self.resolve_lookup(key)?;
        let resolved = lookup.as_bytes();
        match self.source.open(&lookup) {
            Ok(bytes) => Ok(bytes),
            Err(diag) => Err(Cached {
                result: Err(Diag::recoverable(MISSING, Boundary::Data)
                    .at_data(resolved.to_vec(), 0)
                    .with_detail(format!(
                        "hit {} but reading failed: {}",
                        display_bytes(resolved),
                        diag.detail
                    ))),
            }),
        }
    }
    pub fn probe_alpha_channel(&mut self, key: &[u8]) -> Option<bool> {
        let lookup = self.resolve_lookup(key).ok()?;
        let header = self.source.open_prefix(&lookup, ALPHA_HEADER_BYTES).ok()?;
        let present = source_has_alpha_channel(&header);
        self.set_alpha_channel(key, present);
        Some(present)
    }

    pub(crate) fn load_inner(&mut self, key: &[u8]) -> Cached {
        let bytes = match self.read_source(key) {
            Ok(value) => value,
            Err(cached) => return cached,
        };
        let started = std::time::Instant::now();
        let decoded = decode_asset(&bytes, self.tuning);
        match decoded {
            Ok(texture) => {
                self.residency
                    .note_decode(key, texture.width, texture.height, started.elapsed());
                self.decoded += 1;
                self.set_alpha_channel(key, source_has_alpha_channel(&bytes));
                Cached {
                    result: Ok(yu_gfx::Pixels::new_as(texture, HoldKind::Cache)),
                }
            }
            Err(err) => Cached {
                result: Err(Diag::recoverable(DECODE, Boundary::Data)
                    .at_data(key.to_vec(), 0)
                    .with_detail(format!("hit {} but decoding failed: {err}", display_bytes(key)))),
            },
        }
    }
}
