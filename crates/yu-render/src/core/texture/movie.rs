use super::*;
impl TextureStore {
    pub fn resolve_movie(&mut self, asset: &[u8], frame: u32) -> Result<&Texture, Diag> {
        let key = movie_cache_key(asset, frame);
        self.movie_frame_keyed(asset, frame, &key)?;
        let entry = self
            .cache
            .get(key.as_slice())
            .expect("movie frame ensured above");
        Ok(entry
            .cached
            .result
            .as_ref()
            .expect("movie_frame_keyed returns Ok only when the frame succeeded"))
    }

    pub fn resolve_movie_shared(
        &mut self,
        asset: &[u8],
        frame: u32,
    ) -> Result<std::rc::Rc<Texture>, Diag> {
        let key = movie_cache_key(asset, frame);
        self.movie_frame_keyed(asset, frame, &key)
    }

    pub fn movie_container(&mut self, asset: &[u8]) -> MovieSlot {
        if let Some(hit) = self.movies.get(asset) {
            return hit.clone();
        }
        let mut candidates: Vec<Vec<u8>> = vec![asset.to_vec()];
        let mut with_ext = asset.to_vec();
        with_ext.extend_from_slice(b".ymv");
        candidates.push(with_ext);
        let mut slot = MovieSlot::Missing;
        for candidate in candidates {
            let Ok(lookup) = LookupKey::new(&candidate, self.codec) else {
                continue;
            };
            if !self.source.exists(&lookup) {
                continue;
            }
            if let Some(file_len) = self.source.file_len(&lookup) {
                let Ok(header) = self
                    .source
                    .open_prefix(&lookup, yu_format::ymv::HEADER_BYTES)
                else {
                    continue;
                };
                slot =
                    match yu_format::ymv::Ymv::parse_header(&header, &candidate).and_then(|info| {
                        let need = yu_format::ymv::YmvIndex::tables_len(info, &candidate)?;
                        let tables = self.source.open_prefix(&lookup, need)?;
                        yu_format::ymv::YmvIndex::parse_tables(&tables, file_len, &candidate)
                    }) {
                        Ok(index) => MovieSlot::Indexed {
                            path: candidate,
                            lookup,
                            index: std::rc::Rc::new(index),
                        },
                        Err(diag) => MovieSlot::Broken {
                            path: candidate,
                            code: diag.code.to_string(),
                            detail: diag.detail.clone(),
                        },
                    };
                break;
            }
            let Ok(bytes) = self.source.open(&lookup) else {
                continue;
            };
            slot = match yu_format::ymv::DecryptedYmv::from_vec(bytes, &candidate) {
                Ok(container) => MovieSlot::Ready {
                    path: candidate,
                    container: std::rc::Rc::new(container),
                },
                Err(diag) => MovieSlot::Broken {
                    path: candidate,
                    code: diag.code.to_string(),
                    detail: diag.detail.clone(),
                },
            };
            break;
        }
        self.movies.insert(asset.to_vec(), slot.clone());
        slot
    }

    pub(crate) fn movie_frame_keyed(
        &mut self,
        asset: &[u8],
        frame: u32,
        key: &[u8],
    ) -> Result<std::rc::Rc<Texture>, Diag> {
        if !self.cache.contains_key(key) {
            let cached = self.load_movie(asset, frame);
            self.insert_cached(std::rc::Rc::from(key), cached);
            if let Some(previous) = self.movie_keeper.insert(asset.to_vec(), frame) {
                if previous != frame {
                    let stale = movie_cache_key(asset, previous);
                    if let Some(entry) = self.cache.remove(stale.as_slice()) {
                        self.resident_assets.forget(&stale);
                        self.resident_bytes = self.resident_bytes.saturating_sub(entry.bytes);
                        if entry.bytes == 0 {
                            self.failed_entries = self.failed_entries.saturating_sub(1);
                        }
                    }
                    self.fresh.remove(stale.as_slice());
                }
            }
        }
        let entry = Self::touched_entry(&mut self.cache, &mut self.clock, key);
        if entry.cached.result.is_ok() {
            let tex = entry.cached.result.as_ref().expect("checked above");
            return Ok(std::rc::Rc::clone(tex));
        }

        let (diag, issue) = Self::failure_issue(entry, asset);
        self.issues
            .insert((asset.to_vec(), diag.code.clone()), issue);
        Err(diag)
    }

    pub(crate) fn load_movie(&mut self, asset: &[u8], frame: u32) -> Cached {
        let started = std::time::Instant::now();
        let cached = self.load_movie_inner(asset, frame);
        let elapsed_us = started.elapsed().as_micros() as u64;
        self.decode_us = self.decode_us.saturating_add(elapsed_us);
        if let Ok(texture) = &cached.result {
            self.decode_bytes = self.decode_bytes.saturating_add(texture.rgba.len() as u64);
            if self.tuning.asset_timing {
                log::warn!(
                    target: "yu-render",
                    "[movie] asset={} frame={} size={}x{} bytes={} decode={}us",
                    display_bytes(asset),
                    frame,
                    texture.width,
                    texture.height,
                    texture.rgba.len(),
                    elapsed_us
                );
            }
        }
        cached
    }

    pub(crate) fn load_movie_inner(&mut self, asset: &[u8], frame: u32) -> Cached {
        let slot = self.movie_container(asset);
        let owned_planes: Option<(Vec<u8>, usize, usize)>;
        let (candidate, color_jpeg, alpha_jpeg): (Vec<u8>, &[u8], Option<&[u8]>) = match &slot {
            MovieSlot::Missing => {
                return Cached {
                    resolved: None,
                    result: Err(unimplemented(
                        code::MISSING,
                        asset.to_vec(),
                        format!("movie asset does not exist: {}", display_bytes(asset)),
                    )),
                };
            }
            MovieSlot::Broken { path, code, detail } => {
                return Cached {
                    resolved: Some(std::rc::Rc::from(path.as_slice())),
                    result: Err(Diag::recoverable(code::MOVIE, Boundary::Data)
                        .at_data(asset.to_vec(), 0)
                        .with_detail(format!("{code}: {detail}"))),
                };
            }
            MovieSlot::Ready { path, container } => {
                let info = container.info();
                if frame >= info.frames {
                    return movie_frame_error(path, asset, frame, info.frames);
                }
                let Some((color, alpha)) = container.frame_planes(frame) else {
                    return Cached {
                        resolved: Some(std::rc::Rc::from(path.as_slice())),
                        result: Err(Diag::recoverable(code::MOVIE, Boundary::Data)
                            .at_data(asset.to_vec(), 0)
                            .with_detail(format!(
                                "the segment range of frame {frame} is unreadable"
                            ))),
                    };
                };
                (path.clone(), color, alpha)
            }
            MovieSlot::Indexed {
                path,
                lookup,
                index,
            } => {
                let info = index.info();
                if frame >= info.frames {
                    return movie_frame_error(path, asset, frame, info.frames);
                }
                let Some((start, color_len, alpha_len)) = index.frame_span(frame) else {
                    return Cached {
                        resolved: Some(std::rc::Rc::from(path.as_slice())),
                        result: Err(Diag::recoverable(code::MOVIE, Boundary::Data)
                            .at_data(asset.to_vec(), 0)
                            .with_detail(format!(
                                "the segment range of frame {frame} is unreadable"
                            ))),
                    };
                };
                let total = color_len.saturating_add(alpha_len);
                let mut raw = match self.source.open_range(lookup, start, total) {
                    Ok(bytes) if bytes.len() == total => bytes,
                    Ok(bytes) => {
                        return Cached {
                            resolved: Some(std::rc::Rc::from(path.as_slice())),
                            result: Err(Diag::recoverable(code::MOVIE, Boundary::Data)
                                .at_data(asset.to_vec(), start)
                                .with_detail(format!(
                                    "frame {frame} read was truncated (expected {total} bytes, got {})",
                                    bytes.len()
                                ))),
                        };
                    }
                    Err(diag) => {
                        return Cached {
                            resolved: Some(std::rc::Rc::from(path.as_slice())),
                            result: Err(diag),
                        };
                    }
                };
                yu_format::ymv::decrypt_in_place(&mut raw[..color_len]);
                if alpha_len > 0 {
                    yu_format::ymv::decrypt_in_place(&mut raw[color_len..color_len + alpha_len]);
                }
                owned_planes = Some((raw, color_len, alpha_len));
                let (buf, color_len, alpha_len) = owned_planes.as_ref().expect("set above");
                let color = &buf[..*color_len];
                let alpha = (*alpha_len > 0).then(|| &buf[*color_len..*color_len + *alpha_len]);
                (path.clone(), color, alpha)
            }
        };
        let color = match image::load_from_memory_with_format(color_jpeg, image::ImageFormat::Jpeg)
            .or_else(|_| image::load_from_memory(color_jpeg))
        {
            Ok(img) => img.to_rgb8(),
            Err(err) => {
                return Cached {
                    resolved: Some(std::rc::Rc::from(candidate.as_slice())),
                    result: Err(Diag::recoverable(code::DECODE, Boundary::Data)
                        .at_data(asset.to_vec(), 0)
                        .with_detail(format!(
                            "color plane JPEG decode failed (frame {frame}): {err}"
                        ))),
                };
            }
        };
        let (width, height) = (color.width(), color.height());
        if width == 0 || height == 0 {
            return Cached {
                resolved: Some(std::rc::Rc::from(candidate.as_slice())),
                result: Err(Diag::recoverable(code::DECODE, Boundary::Data)
                    .at_data(asset.to_vec(), 0)
                    .with_detail(format!("color plane size is 0 (frame {frame})"))),
            };
        }

        let mut alpha_note = None;
        let alpha = alpha_jpeg.and_then(|jpeg| {
            match image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)
                .or_else(|_| image::load_from_memory(jpeg))
            {
                Ok(img) => {
                    let luma = img.to_luma8();
                    if luma.width() == width && luma.height() == height {
                        Some(luma.into_raw())
                    } else {
                        alpha_note = Some(format!(
                            "alpha plane {}x{} disagrees with the color plane {}x{}; treated as opaque",
                            luma.width(),
                            luma.height(),
                            width,
                            height
                        ));
                        None
                    }
                }
                Err(err) => {
                    alpha_note = Some(format!("alpha plane JPEG decode failed: {err}; treated as opaque"));
                    None
                }
            }
        });
        let rgb = color.as_raw();
        let pixel_count = rgb.len() / 3;
        let mut rgba = vec![0u8; pixel_count * 4];
        if let Some(alpha) = alpha.as_deref() {
            for ((dst, px), &alpha) in rgba
                .chunks_exact_mut(4)
                .zip(rgb.chunks_exact(3))
                .zip(alpha.iter())
            {
                dst[..3].copy_from_slice(px);
                dst[3] = alpha;
            }
        } else {
            for (dst, px) in rgba.chunks_exact_mut(4).zip(rgb.chunks_exact(3)) {
                dst[..3].copy_from_slice(px);
                dst[3] = 255;
            }
        }
        if let Some(note) = alpha_note {
            log::warn!(
                target: "yu-render",
                "[movie] {} frame {}:{}",
                display_bytes(asset),
                frame,
                note
            );
        }
        self.decoded += 1;
        Cached {
            resolved: Some(std::rc::Rc::from(candidate.as_slice())),
            result: Ok(std::rc::Rc::new(Texture {
                width,
                height,
                rgba,
            })),
        }
    }
}
