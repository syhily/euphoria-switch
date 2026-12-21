use std::time::Instant;

use yu_font::AaMode;
use yu_font::CacheLimits;
use yu_font::DrawMode;
use yu_font::FontRenderer;
use yu_font::FontSource;
use yu_font::Gradation;
use yu_font::Rgb;
use yu_font::Rotation;
use yu_font::TextStyle as FontStyle;
use yu_font::cp932;

use crate::core::text::FaceFallback;
use crate::core::text::FaceKey;
use crate::core::text::TextComposer;
use crate::core::text::face::font_source_summary;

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

    pub(crate) fn rebuild_source(&mut self) {
        if self.host_font_bytes.is_empty() {
            return;
        }
        let loaded = if self.host_fonts_only {
            yu_font::FontSource::from_embedded_bytes_list(&self.host_font_bytes)
        } else {
            yu_font::FontSource::load_with_extra_bytes(&self.host_font_bytes)
        };
        match loaded {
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
        if self.host_fonts_only {
            self.rebuild_source();
            return self.renderer.is_some();
        }
        if self.failure.is_some() {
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

    pub(crate) fn default_face_for(&self, source: &FontSource, host_default: Option<&str>) -> Option<yu_font::FaceId> {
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
        let forced = if self.host_fonts_only {
            self.force_font.clone().filter(|family| {
                self.renderer.as_ref().is_some_and(|renderer| {
                    renderer
                        .source()
                        .find_family_prefer(family, yu_font::FaceOrigin::Embedded)
                        .is_some()
                })
            })
        } else {
            self.force_font.clone()
        };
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
                } else if let Some(id) = hit
                    && !source.fullwidth_is_monospace(id)
                {
                    log::warn!(
                        target: "yu-font",
                        "[font] forced family \"{family}\" has PROPORTIONAL metrics; \
                         script-computed centering (X = box/2 - len*SX/2) assumes every \
                         glyph is exactly SX wide, so forced-font text will look off-centre"
                    );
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

    pub(crate) fn font_style(&mut self, style: &yu_gfx::TextStyle) -> Option<(FontStyle, u16, FaceFallback)> {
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
        s.gradation = Gradation::from_script(style.gradation).unwrap_or(Gradation::Direction { octant: 1 });
        s.rotation = Rotation::from_script(style.rotation).unwrap_or(Rotation::None);
        s.draw_mode = if style.draw_mode != 0 {
            DrawMode::Blend
        } else {
            DrawMode::Replace
        };
        Some((s, sy, fallback))
    }

    pub(crate) fn invalidate_font_caches(&mut self, catalog: bool) {
        self.faces.clear();
        self.ascent_cache.clear();
        self.compose_cache.clear();
        self.base_cache.clear();
        self.cache_bytes = 0;
        self.base_cache_bytes = 0;
        if catalog {
            self.catalog_cache = None;
            self.catalog_faces = None;
        }
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.clear_cache();
        }
    }
}
