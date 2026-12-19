use crate::text::TextCell;
use crate::text::TextGlyphDraw;
use crate::text::TextGlyphStyle;
use crate::text::TextStep;
use crate::text::flag;
use crate::text::state::TextState;

impl TextState {
    pub(crate) fn cell(&self, idx: usize) -> TextCell {
        self.cells.get(idx).copied().unwrap_or_default()
    }

    pub(crate) fn bytes_at(&self, off: usize) -> [u8; 2] {
        [
            self.bytes.get(off).copied().unwrap_or(0),
            self.bytes.get(off.wrapping_add(1)).copied().unwrap_or(0),
        ]
    }

    pub(crate) fn advance(cell: &TextCell, full: bool) -> i64 {
        let sx = i64::from(cell.width.max(0));
        if full { sx } else { sx / 2 }
    }

    pub(crate) fn glyph_style(cell: &TextCell) -> TextGlyphStyle {
        TextGlyphStyle {
            fg: cell.fg,
            bg: cell.bg,
            antialias: cell.antialias != 0,
            gradation: cell.gradation,
            bold: cell.bold != 0,
        }
    }

    pub(crate) fn draw_span(&mut self, len: usize, style_idx: usize) -> bool {
        let start = self.reveal_bytes;
        let Some(end) = start.checked_add(len) else {
            return false;
        };
        if end > self.bytes.len() {
            return false;
        }

        let full = len > 1;
        let cell = self.cell(style_idx);
        let mut bytes = smallvec::SmallVec::new();
        bytes.extend_from_slice(&self.bytes[start..end]);
        self.steps.push(TextStep::Glyph(TextGlyphDraw {
            codec: self.codec,
            bytes,
            full,
            x: self.cursor_x,
            y: self.cursor_y,
            width: cell.width,
            height: cell.height,
            style: Self::glyph_style(&cell),
            draw_mode: self.font.draw_mode,
            bno: self.font.bno,
        }));
        self.cursor_x += Self::advance(&cell, full);
        self.reveal_bytes = end;
        true
    }

    pub(crate) fn draw_current(&mut self) -> bool {
        let idx = self.reveal_flags;

        let len = if self.codec == yu_format::Codec::Utf8 {
            self.codec.unit_len_at(&self.bytes, self.reveal_bytes).max(1)
        } else {
            1 + usize::from(self.flags[idx] == flag::FULL)
        };
        self.draw_span(len, idx)
    }
}
