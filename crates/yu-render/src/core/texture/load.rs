mod lookup;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_gfx::ImageFormat;
use yu_vfs::EntryKind;
use yu_vfs::LookupKey;

use crate::core::texture::AssetIssue;
use crate::core::texture::CacheKey;
use crate::core::texture::Cached;
use crate::core::texture::Texture;
use crate::core::texture::TextureStore;
use crate::core::texture::code;
use crate::core::texture::decode_asset;
use crate::core::texture::display_bytes;
use crate::core::texture::paths::split_dir_name;
use crate::core::texture::paths::strip_image_ext;
use crate::core::texture::source_has_alpha_channel;
use crate::core::texture::unimplemented;

impl TextureStore {
    #[must_use]
    pub fn decode_stats(&self) -> (u64, u64) {
        (self.decode_us, self.decode_bytes)
    }
    pub(crate) fn set_alpha_channel(&mut self, key: &[u8], present: bool) {
        if present {
            self.alpha_channel.insert(key.to_vec());
        } else {
            self.alpha_channel.remove(key);
        }
        self.resident_assets.set_alpha_channel(std::rc::Rc::from(key), present);
    }
    pub fn has_alpha_channel(&self, key: &[u8]) -> bool {
        self.alpha_channel.contains(key)
    }
    pub fn set_name_fallback(&mut self, enabled: bool) {
        self.name_fallback = enabled;
    }
    #[must_use]
    pub fn name_fallback_hits(&self) -> u64 {
        self.name_fallback_hits
    }
    pub fn load_shared(&mut self, key: &[u8]) -> Option<std::rc::Rc<Texture>> {
        self.resolve_shared(key).ok()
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
        let texture = std::rc::Rc::new(Texture { width, height, rgba });
        let key: CacheKey = std::rc::Rc::from(key);
        let cached = Cached {
            resolved: Some(std::rc::Rc::clone(&key)),
            result: Ok(texture),
        };
        self.insert_cached(key, cached);
        spare
    }
    pub(crate) fn take_rgba_vec(&mut self, key: &[u8]) -> Option<Vec<u8>> {
        let entry = self.cache.get_mut(key)?;
        let slot = match &mut entry.cached.result {
            Ok(rc) => rc,
            Err(_) => return None,
        };
        let old = std::mem::replace(slot, std::rc::Rc::new(Texture::solid_black_1x1()));
        match std::rc::Rc::try_unwrap(old) {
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
    pub fn cache_len(&self) -> usize {
        self.cache.len()
    }
    pub fn resolved_path(&self, key: &[u8]) -> Option<&[u8]> {
        self.cache.get(key).and_then(|entry| entry.cached.resolved.as_deref())
    }
    pub(crate) fn load(&mut self, key: &[u8]) -> Cached {
        let started = std::time::Instant::now();
        let cached = self.load_inner(key);
        let elapsed_us = started.elapsed().as_micros() as u64;
        self.decode_us = self.decode_us.saturating_add(elapsed_us);
        if let Ok(texture) = &cached.result {
            self.decode_bytes = self.decode_bytes.saturating_add(texture.rgba.len() as u64);
        }
        cached
    }
    pub(crate) fn read_source(&mut self, key: &[u8]) -> Result<(Vec<u8>, Vec<u8>), Cached> {
        let (resolved, lookup) = self.resolve_lookup(key)?;
        match self.source.open(&lookup) {
            Ok(bytes) => Ok((resolved, bytes)),
            Err(diag) => Err(Cached {
                resolved: Some(std::rc::Rc::from(resolved.as_slice())),
                result: Err(Diag::recoverable(code::MISSING, Boundary::Data)
                    .at_data(resolved.clone(), 0)
                    .with_detail(format!(
                        "hit {} but reading failed: {}",
                        display_bytes(&resolved),
                        diag.detail
                    ))),
            }),
        }
    }
    pub(crate) fn load_inner(&mut self, key: &[u8]) -> Cached {
        let (candidate, bytes) = match self.read_source(key) {
            Ok(value) => value,
            Err(cached) => return cached,
        };
        let decoded = decode_asset(&bytes, self.tuning);
        match decoded {
            Ok(texture) => {
                self.decoded += 1;
                self.set_alpha_channel(key, source_has_alpha_channel(&bytes));
                Cached {
                    resolved: Some(std::rc::Rc::from(candidate.as_slice())),
                    result: Ok(std::rc::Rc::new(texture)),
                }
            }
            Err(err) => Cached {
                resolved: Some(std::rc::Rc::from(candidate.as_slice())),
                result: Err(Diag::recoverable(code::DECODE, Boundary::Data)
                    .at_data(candidate.clone(), 0)
                    .with_detail(format!("hit {} but decoding failed: {err}", display_bytes(&candidate)))),
            },
        }
    }
}
