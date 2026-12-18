use super::*;

impl TextComposer {
    #[must_use]
    pub fn default_font(&self) -> Option<&str> {
        self.default_font.as_deref()
    }

    #[must_use]
    pub fn host_default_cp932(&self) -> Option<Vec<u8>> {
        let name = self.default_font.as_deref()?;

        self.renderer
            .as_ref()?
            .source()
            .find_family_prefer(name, yu_font::FaceOrigin::Embedded)?;
        yu_format::Codec::Cp932
            .encode(name, b"fontlist")
            .ok()
            .filter(|bytes| !bytes.is_empty())
    }

    #[must_use]
    pub fn force_font(&self) -> Option<&str> {
        self.force_font.as_deref()
    }

    pub fn font_families(&mut self) -> Vec<Vec<u8>> {
        if !self.ensure() {
            return Vec::new();
        }
        let renderer = self.renderer.as_ref().expect("ensured above");
        let mut seen = std::collections::BTreeSet::new();
        let mut out = Vec::new();
        for entry in renderer.source().catalog() {
            let Ok(bytes) = yu_format::Codec::Cp932.encode(&entry.name, b"fontlist") else {
                continue;
            };
            if seen.insert(bytes.clone()) {
                out.push(bytes);
            }
        }
        out
    }

    pub fn catalog_cp932(&mut self) -> Vec<Vec<u8>> {
        if let Some(hit) = &self.catalog_cache {
            return hit.clone();
        }
        if !self.ensure() {
            return Vec::new();
        }
        let host_name = self.default_font.clone();
        let renderer = self.renderer.as_ref().expect("ensured above");
        let host_face = host_name.as_deref().and_then(|name| {
            renderer
                .source()
                .find_family_prefer(name, yu_font::FaceOrigin::Embedded)
        });
        let host_bytes = host_name.as_deref().and_then(|name| {


            if host_face.is_none()
            {
                log::warn!(
                    target: "yu-font",
                    "[font] host default family \"{name}\" is not installed; \
                     it will not appear in the in-game font list"
                );
                return None;
            }
            match yu_format::Codec::Cp932
                .encode(name, b"fontlist")
                .ok()
                .filter(|bytes| !bytes.is_empty())
            {
                Some(bytes) => Some(bytes),
                None => {
                    log::warn!(
                        target: "yu-font",
                        "[font] host default family \"{name}\" cannot be encoded as                          CP932; it will not appear in the in-game font list"
                    );
                    None
                }
            }
        });
        let mut seen = std::collections::BTreeSet::new();
        let mut out = Vec::new();
        let mut faces = Vec::new();
        if let (Some(bytes), Some(face)) = (&host_bytes, host_face) {
            if seen.insert(bytes.clone()) {
                out.push(bytes.clone());
                faces.push(face);
            }
        }
        for entry in renderer.source().catalog() {
            let renamed =
                host_bytes.is_some() && renderer.source().is_engine_default_family(&entry.name);
            let bytes = if renamed {
                host_bytes.clone().expect("checked above")
            } else {
                match yu_format::Codec::Cp932.encode(&entry.name, b"fontlist") {
                    Ok(bytes) => bytes,
                    Err(_) => continue,
                }
            };
            if !bytes.is_empty() && seen.insert(bytes.clone()) {
                out.push(bytes);
                faces.push(if renamed {
                    host_face.expect("host bytes imply face")
                } else {
                    entry.face
                });
            }
        }
        debug_assert_eq!(out.len(), faces.len());
        self.catalog_cache = Some(out.clone());
        self.catalog_faces = Some(faces);
        out
    }

    pub(crate) fn catalog_face_at(&mut self, no: usize) -> Option<yu_font::FaceId> {
        if self.catalog_faces.is_none() {
            let _ = self.catalog_cp932();
        }
        self.catalog_faces.as_ref()?.get(no).copied()
    }

    pub fn default_family_cp932(&mut self) -> Option<Vec<u8>> {
        if !self.ensure() {
            return None;
        }
        let renderer = self.renderer.as_ref().expect("ensured above");
        let name = renderer.source().default_family_hit()?;
        yu_format::Codec::Cp932
            .encode(name, b"fontlist")
            .ok()
            .filter(|b| !b.is_empty())
    }

    pub fn engine_default_names_cp932(&mut self) -> Vec<Vec<u8>> {
        if !self.ensure() {
            return Vec::new();
        }
        let renderer = self.renderer.as_ref().expect("ensured above");
        let source = renderer.source();
        let mut out = Vec::new();
        for entry in source.catalog() {
            if !source.is_engine_default_family(&entry.name) {
                continue;
            }
            let Ok(bytes) = yu_format::Codec::Cp932.encode(&entry.name, b"fontlist") else {
                continue;
            };
            if !bytes.is_empty() && !out.contains(&bytes) {
                out.push(bytes);
            }
        }
        out
    }

    pub fn add_font_bytes(&mut self, bytes: &[Vec<u8>]) {
        self.host_font_bytes.extend(bytes.iter().cloned());
        self.rebuild_source();
    }

    pub(crate) fn rebuild_source(&mut self) {
        if self.host_font_bytes.is_empty() {
            return;
        }
        match yu_font::FontSource::load_with_extra_bytes(&self.host_font_bytes) {
            Ok(source) => {
                let summary = font_source_summary(&source, 0);
                log::info!(target: "yu-font", "{}", summary);
                self.source_summary = Some(summary);
                let mut renderer = FontRenderer::new(source, CacheLimits::default());
                renderer.set_trace(self.tuning.font_trace);
                renderer.set_fallback(self.tuning.font_fallback);
                self.renderer = Some(renderer);
                self.failure = None;

                self.faces.clear();
                self.ascent_cache.clear();
                self.compose_cache.clear();
                self.base_cache.clear();
                self.cache_bytes = 0;
                self.base_cache_bytes = 0;
                self.catalog_cache = None;
                self.catalog_faces = None;
            }
            Err(diag) => {
                log::error!(
                    target: "yu-font",
                    "[font] host font bytes unusable: {} {}",
                    diag.code,
                    diag.detail
                );
                self.failure = Some(format!("{}: {}", diag.code, diag.detail));
            }
        }
    }

    pub(crate) fn ensure(&mut self) -> bool {
        if self.renderer.is_some() {
            return true;
        }
        if let Some(why) = &self.failure {
            let _ = why;
            return false;
        }
        let started = Instant::now();
        match FontSource::load_system_fonts() {
            Ok(source) => {
                let summary = font_source_summary(&source, started.elapsed().as_millis());
                log::info!(target: "yu-font", "{}", summary);
                self.source_summary = Some(summary);
                let mut renderer = FontRenderer::new(source, CacheLimits::default());
                renderer.set_trace(self.tuning.font_trace);
                renderer.set_fallback(self.tuning.font_fallback);
                self.renderer = Some(renderer);
                self.failure = None;
                self.load_ms = Some(started.elapsed().as_millis());
                true
            }
            Err(diag) => {
                log::error!(
                    target: "yu-font",
                    "[font] system font enumeration failed: {} {}",
                    diag.code,
                    diag.detail
                );
                self.failure = Some(format!("{}: {}", diag.code, diag.detail));
                false
            }
        }
    }

    pub(crate) fn default_face_for(
        &self,
        source: &FontSource,
        host_default: Option<&str>,
    ) -> Option<yu_font::FaceId> {
        if let Some(name) = host_default {
            if let Some(face) = source.find_family_prefer(name, yu_font::FaceOrigin::Embedded) {
                return Some(face);
            }
            log::warn!(
                target: "yu-font",
                "[font] host default family \"{name}\" is not installed; \
                 falling back to the engine default family"
            );
        }
        source.default_face().ok()
    }

    pub fn resolve_face(&mut self, key: &FaceKey) -> Option<(yu_font::FaceId, FaceFallback)> {
        if let Some(hit) = self.faces.get(key) {
            return hit.clone();
        }
        if !self.ensure() {
            return None;
        }
        let forced = self.force_font.clone();
        let no_face = if forced.is_none() {
            match key {
                FaceKey::No(no) if *no >= 0 => self.catalog_face_at(*no as usize),
                _ => None,
            }
        } else {
            None
        };
        let renderer = self.renderer.as_ref()?;
        let source = renderer.source();
        let host_default = self.default_font.clone();
        let face = match forced {
            Some(family) => {
                let hit = source.find_family(&family);
                if hit.is_none() {
                    log::warn!(
                        target: "yu-font",
                        "[font] forced family \"{family}\" not installed; \
                         every FONT request will fail (drop --font to restore script semantics)"
                    );
                } else if let Some(id) = hit {
                    if !source.fullwidth_is_monospace(id) {
                        log::warn!(
                            target: "yu-font",
                            "[font] forced family \"{family}\" has PROPORTIONAL metrics; \
                             script-computed centering (X = box/2 - len*SX/2) assumes every \
                             glyph is exactly SX wide, so forced-font text will look off-centre"
                        );
                    }
                }
                hit.map(|face| (face, FaceFallback::None))
            }
            None => match key {
                FaceKey::Name(bytes) => {
                    let text: String = cp932::decode(bytes).chars.into_iter().collect();
                    if text.is_empty() {
                        self.default_face_for(source, host_default.as_deref())
                            .map(|face| (face, FaceFallback::None))
                    } else if source.is_engine_default_family(&text) {
                        self.default_face_for(source, host_default.as_deref())
                            .map(|face| (face, FaceFallback::None))
                    } else {
                        match source.find_family_prefer(&text, yu_font::FaceOrigin::Embedded) {
                            Some(face) => Some((face, FaceFallback::None)),

                            None => self
                                .default_face_for(source, host_default.as_deref())
                                .map(|face| (face, FaceFallback::Name(bytes.clone()))),
                        }
                    }
                }
                FaceKey::No(no) => {
                    if *no < 0 {
                        None
                    } else {
                        no_face.map(|face| (face, FaceFallback::None))
                    }
                }
                FaceKey::Default => self
                    .default_face_for(source, host_default.as_deref())
                    .map(|face| (face, FaceFallback::None)),
            },
        };
        self.faces.insert(key.clone(), face.clone());

        let want = key.describe();
        match &face {
            Some((id, fallback)) => {
                let how = match fallback {
                    FaceFallback::None => "exact",
                    FaceFallback::Name(_) => "name-fallback",
                };
                let line = format!("[font] {want} -> {how} {}", source.describe_face(*id));
                if matches!(fallback, FaceFallback::None) {
                    log::info!(target: "yu-font", "{line}");
                } else {
                    log::warn!(target: "yu-font", "{line}");
                }
            }
            None => log::warn!(target: "yu-font", "[font] {want} -> unresolvable"),
        }
        face
    }

    pub(crate) fn font_style(
        &mut self,
        style: &yu_gfx::TextStyle,
    ) -> Option<(FontStyle, u16, FaceFallback)> {
        let key = FaceKey::of_style(style);
        let (face, fallback) = self.resolve_face(&key)?;

        let sx = style.size_x.clamp(0, 0x100) as u16;
        let sy = style.size_y.clamp(0, 0x100) as u16;
        let sx = if sx == 0 { 20 } else { sx };
        let sy = if sy == 0 { 20 } else { sy };
        let mut s = FontStyle::engine_default(face);
        s.sx = sx;
        s.sy = sy;
        s.bold = style.bold;
        s.aa = if style.antialias {
            AaMode::Grayscale
        } else {
            AaMode::None
        };
        s.color = Rgb::from_rgb_u32(style.color & 0x00ff_ffff);

        s.color2 = Rgb::from_rgb_u32(style.color2.unwrap_or(style.color) & 0x00ff_ffff);
        s.gradation =
            Gradation::from_script(style.gradation).unwrap_or(Gradation::Direction { octant: 1 });
        s.rotation = Rotation::from_script(style.rotation).unwrap_or(Rotation::None);
        s.draw_mode = if style.draw_mode != 0 {
            DrawMode::Blend
        } else {
            DrawMode::Replace
        };
        Some((s, sy, fallback))
    }
}
