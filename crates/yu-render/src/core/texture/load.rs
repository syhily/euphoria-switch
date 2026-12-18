use super::*;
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
        self.resident_assets
            .set_alpha_channel(std::rc::Rc::from(key), present);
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

    pub fn insert_rgba(
        &mut self,
        key: &[u8],
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    ) -> Option<Vec<u8>> {
        debug_assert_eq!(rgba.len(), width as usize * height as usize * 4);
        let spare = self.take_rgba_vec(key);
        self.set_alpha_channel(key, false);
        let texture = std::rc::Rc::new(Texture {
            width,
            height,
            rgba,
        });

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
        let mut out: Vec<AssetIssue> = self
            .issues
            .values()
            .map(|issue| (**issue).clone())
            .collect();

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
        self.cache
            .get(key)
            .and_then(|entry| entry.cached.resolved.as_deref())
    }

    pub(crate) fn load(&mut self, key: &[u8]) -> Cached {
        let started = std::time::Instant::now();
        let cached = self.load_inner(key);
        let elapsed_us = started.elapsed().as_micros() as u64;
        self.decode_us = self.decode_us.saturating_add(elapsed_us);
        if let Ok(texture) = &cached.result {
            self.decode_bytes = self.decode_bytes.saturating_add(texture.rgba.len() as u64);
            if self.tuning.asset_timing {
                log::warn!(
                    target: "yu-render",
                    "[asset] key={} size={}x{} bytes={} decode={}us",
                    display_bytes(key),
                    texture.width,
                    texture.height,
                    texture.rgba.len(),
                    elapsed_us
                );
            }
        }
        cached
    }

    pub(crate) fn codec_as_format(codec: Codec) -> yu_format::Codec {
        match codec {
            Codec::Cp932 => yu_format::Codec::Cp932,
            Codec::Gbk => yu_format::Codec::Gbk,
            Codec::Big5 => yu_format::Codec::Big5,
        }
    }

    pub(crate) fn name_encoding_fallback(&self, candidate: &[u8]) -> Option<Vec<u8>> {
        if candidate.iter().all(|b| *b < 0x80) {
            return None;
        }

        let script = Self::codec_as_format(self.codec);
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
                    .ok()
                    .is_some_and(|text| text.eq_ignore_ascii_case(&want))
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
        let script = Self::codec_as_format(self.codec);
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
                log::info!(
                    target: "yu-render",
                    "[asset] name-encoding fallback: {} -> {}",
                    display_bytes(&candidate),
                    display_bytes(&actual)
                );
                self.name_fallback_hits = self.name_fallback_hits.saturating_add(1);
                resolved = actual;
                lookup = actual_key;
            }
            if let Some(format) = format {
                if format == ImageFormat::Psb || matches!(format, ImageFormat::Other(_)) {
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
                    .with_detail(format!(
                        "hit {} but decoding failed: {err}",
                        display_bytes(&candidate)
                    ))),
            },
        }
    }
}
