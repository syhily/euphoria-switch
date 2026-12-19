use yu_diag::Boundary;
use yu_diag::Diag;
use yu_gfx::ImageFormat;
use yu_vfs::EntryKind;
use yu_vfs::LookupKey;

use crate::core::texture::Cached;
use crate::core::texture::TextureStore;
use crate::core::texture::code;
use crate::core::texture::display_bytes;
use crate::core::texture::paths::split_dir_name;
use crate::core::texture::paths::strip_image_ext;
use crate::core::texture::unimplemented;

impl TextureStore {
    pub(crate) fn name_encoding_fallback(&self, candidate: &[u8]) -> Option<Vec<u8>> {
        if candidate.iter().all(|b| *b < 0x80) {
            return None;
        }
        let script = self.codec;
        let (dir, name) = split_dir_name(candidate, self.codec);
        let want = script.decode(name, name).ok()?;
        let dir_key = LookupKey::new(dir, self.codec).ok()?;
        let entries = self.source.list(&dir_key).ok()?;
        let mut hit: Option<Vec<u8>> = None;
        for entry in entries {
            if entry.kind != EntryKind::File || entry.name == name {
                continue;
            }
            let matched = yu_format::Codec::ALL.iter().any(|codec| {
                codec
                    .decode(&entry.name, &entry.name)
                    .is_ok_and(|text| text.eq_ignore_ascii_case(&want))
            });
            if matched {
                if hit.is_some() {
                    return None;
                }
                hit = Some(entry.name.clone());
            }
        }
        let entry = hit?;
        let mut full = dir.to_vec();
        full.extend_from_slice(&entry);
        Some(full)
    }
    pub(crate) fn encoding_mismatch_hint(&self, key: &[u8]) -> Option<String> {
        if key.iter().all(|b| *b < 0x80) {
            return None;
        }
        let script = self.codec;
        let key_text = script.decode(key, key).ok()?;
        let (dir, name) = split_dir_name(key, self.codec);
        let name_text = script.decode(name, name).ok()?;
        let name_stem = strip_image_ext(&name_text);
        let dir_key = LookupKey::new(dir, self.codec).ok()?;
        let entries = self.source.list(&dir_key).ok()?;
        for entry in entries {
            if entry.kind != EntryKind::File || entry.name == name {
                continue;
            }
            for codec in yu_format::Codec::ALL {
                let Ok(text) = codec.decode(&entry.name, &entry.name) else {
                    continue;
                };
                if strip_image_ext(&text).eq_ignore_ascii_case(name_stem) {
                    return Some(format!(
                        "; an entry with the same name exists under a different codec: script {} `{}` ↔ data source {} `{}`",
                        script.as_str(),
                        key_text,
                        codec.as_str(),
                        text
                    ));
                }
            }
        }
        None
    }
    pub(crate) fn resolve_lookup(&mut self, key: &[u8]) -> Result<(Vec<u8>, LookupKey), Cached> {
        let candidates = self.candidates(key);
        for (candidate, format) in candidates {
            let mut lookup = match LookupKey::new(&candidate, self.codec) {
                Ok(lookup) => lookup,
                Err(diag) => {
                    return Err(Cached {
                        resolved: None,
                        result: Err(unimplemented(
                            code::MISSING,
                            key.to_vec(),
                            format!(
                                "candidate path cannot be normalized: {} ({})",
                                display_bytes(&candidate),
                                diag.detail
                            ),
                        )),
                    });
                }
            };
            let mut resolved = candidate.clone();
            if !self.source.exists(&lookup) {
                if !self.name_fallback {
                    continue;
                }
                let Some(actual) = self.name_encoding_fallback(&candidate) else {
                    continue;
                };
                let Ok(actual_key) = LookupKey::new(&actual, self.codec) else {
                    continue;
                };
                if !self.source.exists(&actual_key) {
                    continue;
                }
                log :: info ! (target : "yu-render" , "[asset] name-encoding fallback: {} -> {}" , display_bytes (& candidate) , display_bytes (& actual));
                self.name_fallback_hits = self.name_fallback_hits.saturating_add(1);
                resolved = actual;
                lookup = actual_key;
            }
            if let Some(format) = format
                && (format == ImageFormat::Psb || matches!(format, ImageFormat::Other(_)))
            {
                return Err(Cached {
                    resolved: Some(std::rc::Rc::from(resolved.as_slice())),
                    result: Err(unimplemented(
                        code::UNSUPPORTED,
                        key.to_vec(),
                        format!(
                            "hit {}: no decoder for engine format code {}",
                            display_bytes(&resolved),
                            format.as_str()
                        ),
                    )),
                });
            }
            return Ok((resolved, lookup));
        }
        let tried = self.candidates(key).len();
        let hint = self.encoding_mismatch_hint(key).unwrap_or_default();
        Err(Cached {
            resolved: None,
            result: Err(Diag::recoverable(code::MISSING, Boundary::Data)
                .at_data(key.to_vec(), 0)
                .with_detail(format!(
                    "asset {} does not exist; tried {tried} candidates{hint}",
                    display_bytes(key)
                ))),
        })
    }
}
