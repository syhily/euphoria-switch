use std::collections::HashMap;
use std::sync::Arc;

use yu_diag::Diag;

use crate::CacheLimits;
use crate::FaceId;
use crate::FontSource;
use crate::GlyphBitmap;
use crate::GlyphCache;
use crate::GlyphKey;
use crate::GradationScope;
use crate::RasterParams;
use crate::Rasterizer;
use crate::Rgb;
use crate::Rotation;
use crate::StylePolicy;
use crate::TextStyle;
use crate::code;
use crate::image::GlyphImage;
use crate::render::CellRect;
use crate::render::FALLBACK_MEMO_CAP;
use crate::render::compose::compose_glyph;
use crate::sheet::GlyphSheet;
use crate::sheet::SheetStyle;
use crate::sheet::sheet_bitmap;
use crate::sheet::sheet_eligible;
use crate::store::Claim;
use crate::store::GlyphStore;
use crate::vertical_form::vertical_form;

type ShapeKey = (FaceId, char, u16, u16, bool, i16, crate::style::AaMode);

fn shape_key(style: &TextStyle, ch: char) -> ShapeKey {
    (
        style.face,
        ch,
        style.sx,
        style.sy,
        style.bold,
        style.italic.quantized(),
        style.aa,
    )
}

fn mask_eligible(style: &TextStyle) -> bool {
    style.color == style.color2
        && style.outline.is_none()
        && style.shadow.is_none()
        && style.rotation == Rotation::None
        && style.gradation_scope != GradationScope::WholeRun
}

fn sheet_style_of(style: &TextStyle) -> SheetStyle {
    SheetStyle {
        sx: style.sx,
        sy: style.sy,
        bold: style.bold,
    }
}

const SHAPE_CACHE_MAX_ENTRIES: usize = 8192;

pub struct FontRenderer {
    pub(super) source: FontSource,
    pub(super) rasterizer: Rasterizer,
    pub(super) cache: GlyphCache,
    pub(super) fallback: bool,
    pub(super) fallback_memo: std::collections::HashMap<(FaceId, char), Option<FaceId>>,
    shapes: HashMap<ShapeKey, Arc<GlyphBitmap>>,
    store: Option<Arc<GlyphStore>>,
    sheet: Option<Arc<GlyphSheet>>,
    face_families: HashMap<FaceId, String>,
    sheet_hits: u64,
    rasterizations: u64,
}

impl FontRenderer {
    #[must_use]
    pub fn new(source: FontSource, limits: CacheLimits) -> Self {
        Self {
            source,
            rasterizer: Rasterizer::new(),
            cache: GlyphCache::new(limits),
            fallback: false,
            fallback_memo: std::collections::HashMap::new(),
            shapes: HashMap::new(),
            store: None,
            sheet: None,
            face_families: HashMap::new(),
            sheet_hits: 0,
            rasterizations: 0,
        }
    }

    pub fn set_trace(&mut self, trace: bool) {
        self.rasterizer.set_trace(trace);
    }

    pub fn set_fallback(&mut self, fallback: bool) {
        if self.fallback != fallback {
            self.fallback = fallback;

            self.cache.clear();
        }
    }

    #[must_use]
    pub fn fallback(&self) -> bool {
        self.fallback
    }

    pub fn set_store(&mut self, store: Option<Arc<GlyphStore>>) {
        self.store = store;
    }

    pub fn set_sheet(&mut self, sheet: Option<Arc<GlyphSheet>>) {
        if let Some(sheet) = &sheet {
            self.source.add_sheet_families(sheet.families());
        }
        self.sheet = sheet;
        self.shapes.clear();
        self.face_families.clear();
        if let Some(store) = &self.store {
            store.clear();
        }
    }

    #[must_use]
    pub fn sheet(&self) -> Option<&Arc<GlyphSheet>> {
        self.sheet.as_ref()
    }

    fn family_of(&mut self, face: FaceId) -> Option<String> {
        if let Some(family) = self.face_families.get(&face) {
            return Some(family.clone());
        }
        let family = self
            .source
            .catalog()
            .iter()
            .find(|entry| entry.face == face)
            .map(|entry| entry.name.clone())?;
        self.face_families.insert(face, family.clone());
        Some(family)
    }

    pub(crate) fn sheet_lookup(&mut self, style: &TextStyle, ch: char) -> Option<Arc<GlyphBitmap>> {
        if !sheet_eligible(style.italic) {
            return None;
        }
        let family = self.family_of(style.face)?;
        let sheet = self.sheet.as_deref()?;
        let bitmap = sheet_bitmap(sheet, &family, sheet_style_of(style), ch, style.aa)?;
        self.sheet_hits += 1;
        crate::sheet::bump_global_hits();
        let arc = Arc::new(bitmap);
        self.shapes.insert(shape_key(style, ch), Arc::clone(&arc));
        Some(arc)
    }

    pub fn render_glyph_mask(&mut self, ch: char, style: &TextStyle) -> Result<Option<(Arc<GlyphBitmap>, Rgb)>, Diag> {
        if !mask_eligible(style) {
            return Ok(None);
        }
        let (ch, style) = self.resolve_vertical(ch, *style);
        Ok(Some((self.rasterize_base(ch, &style)?, style.color)))
    }

    #[must_use]
    pub fn sheet_hits(&self) -> u64 {
        self.sheet_hits
    }

    #[must_use]
    pub fn rasterizations(&self) -> u64 {
        self.rasterizations
    }

    #[must_use]
    pub fn source(&self) -> &FontSource {
        &self.source
    }

    pub fn clear_cache(&mut self) {
        self.cache.clear();
        self.shapes.clear();
        self.face_families.clear();
        if let Some(store) = &self.store {
            store.clear();
        }
    }

    pub fn has_glyph(&mut self, key: &GlyphKey) -> bool {
        if self.cache.contains(key) || self.store.as_ref().is_some_and(|store| store.get(key).is_some()) {
            return true;
        }
        if self.sheet.is_none() || key.italic_q != 0 {
            return false;
        }
        let Some(family) = self.family_of(key.face) else {
            return false;
        };
        let style = SheetStyle {
            sx: key.sx,
            sy: key.sy,
            bold: key.bold,
        };
        if self
            .sheet
            .as_deref()
            .is_some_and(|sheet| sheet.covers(&family, style, key.ch))
        {
            return true;
        }
        crate::sheet::record_sheet_miss(&family, style, key.ch);
        false
    }

    pub fn render_glyph(&mut self, ch: char, style: &TextStyle, policy: StylePolicy) -> Result<Arc<GlyphImage>, Diag> {
        let (ch, style) = self.resolve_vertical(ch, *style);
        let style = &style;
        style.validate(policy)?;
        let cell = self.cell_rect(style);
        if style.gradation_scope == GradationScope::WholeRun {
            let base = self.rasterize_base(ch, style)?;
            return Ok(Arc::new(compose_glyph(&base, style, None, cell)));
        }
        let key = GlyphKey::from_style(ch, style);
        if let Some(hit) = self.cache.get(&key) {
            return Ok(hit);
        }
        let Some(store) = self.store.clone() else {
            let image = self.render_owned(ch, style)?;
            return Ok(self.cache.insert(key, image));
        };
        match store.claim(&key) {
            Claim::Ready(image) => Ok(self.cache.insert(key, image)),
            Claim::Busy => match store.wait_busy(&key) {
                Some(image) => Ok(self.cache.insert(key, image)),
                None => {
                    let image = self.render_owned(ch, style)?;
                    store.complete(key, Arc::clone(&image));
                    Ok(self.cache.insert(key, image))
                }
            },
            Claim::Claimed => match self.render_owned(ch, style) {
                Ok(image) => {
                    store.complete(key, Arc::clone(&image));
                    Ok(self.cache.insert(key, image))
                }
                Err(diag) => {
                    store.abandon(&key);
                    Err(diag)
                }
            },
        }
    }

    fn render_owned(&mut self, ch: char, style: &TextStyle) -> Result<Arc<GlyphImage>, Diag> {
        let cell = self.cell_rect(style);
        let base = self.rasterize_base(ch, style)?;
        Ok(Arc::new(compose_glyph(&base, style, None, cell)))
    }

    fn cell_rect(&self, style: &TextStyle) -> CellRect {
        let ascent = if style.rotation == Rotation::QuarterClockwise {
            self.source
                .ascent_px(style.face, style.sy)
                .map_or(0, |a| a.round() as i32)
        } else {
            0
        };
        CellRect {
            x: 0,
            y: -ascent,
            width: i32::from(style.sx),
            height: i32::from(style.sy),
        }
    }

    fn resolve_vertical(&self, ch: char, mut style: TextStyle) -> (char, TextStyle) {
        if !style.vertical {
            return (ch, style);
        }
        let Some(form) = vertical_form(ch) else {
            return (ch, style);
        };
        if !self.source.face_has_char(style.face, form) {
            return (ch, style);
        }
        style.rotation = Rotation::None;
        (form, style)
    }

    pub(super) fn rasterize_base(&mut self, ch: char, style: &TextStyle) -> Result<Arc<GlyphBitmap>, Diag> {
        let params = RasterParams {
            sx: style.sx,
            sy: style.sy,
            bold: style.bold,
            italic: style.italic,
            aa: style.aa,
        };
        if self.sheet.is_none() {
            let shape = shape_key(style, ch);
            if let Some(hit) = self.shapes.get(&shape) {
                return Ok(Arc::clone(hit));
            }
        } else if let Some(hit) = self.sheet_lookup(style, ch) {
            return Ok(hit);
        }
        if self.sheet.is_some()
            && let Some(family) = self.family_of(style.face)
        {
            crate::sheet::record_sheet_miss(&family, sheet_style_of(style), ch);
        }
        self.rasterizations += 1;
        let base = match self.rasterizer.rasterize(&self.source, style.face, ch, params) {
            Ok(base) => base,
            Err(diag) if self.fallback && diag.code == code::font::GLYPH_MISSING => {
                let Some(face) = self.fallback_face(style.face, ch) else {
                    return Err(diag);
                };

                self.rasterizations += 1;
                self.rasterizer.rasterize(&self.source, face, ch, params)?
            }
            Err(diag) => return Err(diag),
        };
        let base = Arc::new(base);
        if self.sheet.is_none() {
            let shape = shape_key(style, ch);
            if self.shapes.len() >= SHAPE_CACHE_MAX_ENTRIES {
                self.shapes.clear();
            }
            self.shapes.insert(shape, Arc::clone(&base));
        }
        Ok(base)
    }

    pub(super) fn fallback_face(&mut self, primary: FaceId, ch: char) -> Option<FaceId> {
        if let Some(hit) = self.fallback_memo.get(&(primary, ch)) {
            return *hit;
        }
        let hit = self.pick_fallback_face(primary, ch);
        if self.fallback_memo.len() >= FALLBACK_MEMO_CAP {
            self.fallback_memo.clear();
        }
        self.fallback_memo.insert((primary, ch), hit);
        match hit {
            Some(face) => log::info!(
                target: "yu-font",
                "[font] U+{:04X} missing in face {} -> fallback {}",
                ch as u32,
                primary.index(),
                self.source.describe_face(face)
            ),
            None => log::debug!(
                target: "yu-font",
                "[font] U+{:04X} missing in face {} -> no fallback face",
                ch as u32,
                primary.index()
            ),
        }
        hit
    }

    pub(super) fn pick_fallback_face(&self, primary: FaceId, ch: char) -> Option<FaceId> {
        self.source
            .catalog()
            .iter()
            .filter(|entry| entry.face != primary)
            .map(|entry| entry.face)
            .find(|face| self.source.face_has_char(*face, ch))
    }
}
