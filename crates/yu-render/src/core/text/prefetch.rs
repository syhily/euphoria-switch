use std::sync::Arc;

use yu_font::FontRenderer;
use yu_font::GlyphKey;
use yu_font::GlyphPrefetch;
use yu_font::GlyphStore;
use yu_font::PrefetchJob;

use crate::core::text::TextComposer;

const QUEUED_MEMO_CAP: usize = 8192;

impl TextComposer {
    pub fn set_glyph_sheet(&mut self, bytes: yu_font::SheetBytes) -> Result<(), String> {
        let sheet = yu_font::GlyphSheet::parse(bytes).map_err(|diag| format!("{:?}", diag.code))?;
        let families: Vec<&str> = sheet.families().iter().map(|family| family.name.as_str()).collect();
        log::info!(
            target: "yu-font",
            "[glyph-sheet] attached: families {families:?}, {} groups, {} glyphs, {} bytes, styles {:?}",
            sheet.group_count(),
            sheet.glyph_count(),
            sheet.byte_len(),
            sheet.styles()
        );
        self.glyph_sheet = Some(Arc::new(sheet));
        self.prefetch = None;
        self.attach_glyph_sheet();
        self.attach_glyph_prefetch();
        self.invalidate_font_caches(true);
        Ok(())
    }

    pub(crate) fn attach_glyph_sheet(&mut self) {
        let sheet = self.glyph_sheet.clone();
        if let (Some(renderer), Some(sheet)) = (self.renderer.as_mut(), sheet) {
            renderer.set_sheet(Some(sheet));
        }
    }

    #[must_use]
    pub fn glyph_sheet_hits(&self) -> u64 {
        yu_font::sheet_hits().max(self.renderer.as_ref().map_or(0, FontRenderer::sheet_hits))
    }

    #[must_use]
    pub fn glyph_sheet_misses(&self) -> u64 {
        yu_font::sheet_misses()
    }

    #[must_use]
    pub fn glyph_sheet_groups(&self) -> usize {
        self.glyph_sheet.as_ref().map_or(0, |sheet| sheet.group_count())
    }

    pub(crate) fn attach_glyph_prefetch(&mut self) {
        if self.host_font_bytes.is_empty() {
            return;
        }
        if self.glyph_sheet.is_some() {
            self.prefetch = None;
            self.prefetch_fonts = self.host_font_bytes.clone();
            self.queued.clear();
            if let Some(renderer) = self.renderer.as_mut() {
                renderer.set_store(None);
            }
            return;
        }
        let unchanged = self
            .prefetch_fonts
            .iter()
            .zip(&self.host_font_bytes)
            .all(|(a, b)| Arc::ptr_eq(a, b))
            && self.prefetch_fonts.len() == self.host_font_bytes.len();
        if unchanged && self.prefetch.is_some() {
            return;
        }
        self.prefetch = None;
        let store = self.prefetch_store.get_or_insert_with(GlyphStore::shared).clone();
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.set_store(Some(Arc::clone(&store)));
        }
        self.prefetch = GlyphPrefetch::spawn(
            &self.host_font_bytes,
            self.tuning.font_fallback,
            store,
            self.glyph_sheet.clone(),
            self.tuning.glyph_prefetch_workers,
        );
        self.prefetch_fonts = self.host_font_bytes.clone();
        self.queued.clear();
    }

    pub fn prefetch_text(&mut self, texts: &[Vec<u8>], style: &yu_gfx::TextStyle) -> usize {
        if self.prefetch.is_none() {
            return 0;
        }
        let Some((font_style, _sy, _fallback)) = self.font_style(style) else {
            return 0;
        };
        let Some(prefetch) = self.prefetch.as_ref() else {
            return 0;
        };
        let mut submitted = 0usize;
        for text in texts {
            let decoded = self.decode_display(text);
            for ch in decoded.0 {
                let key = GlyphKey::from_style(ch, &font_style);
                if self.renderer.as_mut().is_some_and(|renderer| renderer.has_glyph(&key)) || !self.queued.insert(key) {
                    continue;
                }
                let job = PrefetchJob {
                    key,
                    style: font_style,
                    ch,
                };
                if prefetch.submit(job) {
                    submitted += 1;
                } else {
                    self.queued.remove(&key);
                }
            }
        }
        if self.queued.len() > QUEUED_MEMO_CAP {
            self.queued.clear();
        }
        submitted
    }

    pub fn prefetch_text_page(&mut self, bytes: &[u8], style: &yu_gfx::TextStyle) -> usize {
        if self.prefetch.is_none() || bytes.is_empty() {
            return 0;
        }
        if self
            .prefetch_page
            .as_ref()
            .is_some_and(|(seen, seen_style)| seen.as_slice() == bytes && seen_style == style)
        {
            return 0;
        }
        let submitted = self.prefetch_text(std::slice::from_ref(&bytes.to_vec()), style);
        self.prefetch_page = Some((bytes.to_vec(), style.clone()));
        submitted
    }

    #[must_use]
    pub fn glyph_store_len(&self) -> usize {
        self.prefetch_store.as_ref().map_or(0, |store| store.len())
    }
}
