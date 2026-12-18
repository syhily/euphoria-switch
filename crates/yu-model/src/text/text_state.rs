use super::*;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextState {
    pub codec: yu_format::Codec,

    pub layer_id: Vec<u8>,

    pub bytes: Vec<u8>,

    pub flags: Vec<u8>,

    pub cells: Vec<TextCell>,

    pub font: TextFontState,

    pub output_mode: u8,

    pub wait_ms: i64,

    pub autoreturn: i64,

    pub autopage: i64,

    pub autoclick: i64,

    pub click: bool,

    pub clear_pending: bool,

    pub clear_seq: u64,

    pub page_clear_seq: u64,

    pub reveal_flags: usize,

    pub reveal_bytes: usize,

    pub timer_reset: bool,

    pub skip_mode: bool,

    pub cursor_x: i64,
    pub cursor_y: i64,

    pub click_buttons: [i64; 4],

    pub skip_buttons: [i64; 4],

    pub(crate) window: Option<(i64, i64)>,

    pub(crate) last_char_ms: u32,

    pub steps: Vec<TextStep>,
}

impl Default for TextState {
    fn default() -> Self {
        Self {
            codec: yu_format::Codec::Cp932,
            layer_id: Vec::new(),
            bytes: Vec::new(),
            flags: Vec::new(),
            cells: Vec::new(),
            font: TextFontState::default(),

            output_mode: 1,
            wait_ms: 0,
            autoreturn: 1,
            autopage: 1,
            autoclick: 1,
            click: false,
            clear_pending: false,
            clear_seq: 0,
            page_clear_seq: 0,
            reveal_flags: 0,
            reveal_bytes: 0,
            timer_reset: true,
            skip_mode: false,
            cursor_x: 0,
            cursor_y: 0,

            click_buttons: [1, 13, 0x3ff, 0x3ff],
            skip_buttons: [17, 0x3ff, 0x3ff, 0x3ff],
            window: None,
            last_char_ms: 0,
            steps: Vec::new(),
        }
    }
}

impl TextState {
    #[must_use]
    pub fn with_codec(codec: yu_format::Codec) -> Self {
        Self {
            codec,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn window(&self) -> Option<(i64, i64)> {
        self.window
    }

    pub fn set_window(&mut self, size: Option<(i64, i64)>) {
        self.window = size;
    }

    #[must_use]
    pub fn steps_len(&self) -> usize {
        self.steps.len()
    }

    #[must_use]
    pub fn steps(&self) -> &[TextStep] {
        &self.steps
    }

    #[must_use]
    pub fn text_frame(&self, since: usize) -> TextFrame {
        let since = since.min(self.steps.len());
        TextFrame {
            layer_id: self.layer_id.clone(),
            output_mode: self.output_mode,
            page_clear_seq: self.page_clear_seq,
            cursor_x: self.cursor_x,
            cursor_y: self.cursor_y,
            click: self.click,
            bytes: self.bytes.clone(),
            flags: self.flags.clone(),
            font: self.font,
            first_step: since,
            total_steps: self.steps.len(),
            steps: self.steps[since..].to_vec(),
        }
    }

    pub fn append_text(&mut self, bytes: &[u8]) {
        self.append_text_with_codec(self.codec, bytes);
    }

    #[must_use]
    pub fn fold_text_out_bytes(codec: yu_format::Codec, bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0usize;
        while i < bytes.len() {
            let width = if codec == yu_format::Codec::Utf8 {
                codec.unit_len_at(bytes, i).max(1)
            } else {
                1 + usize::from(codec.is_lead(bytes[i]))
            };
            let end = (i + width).min(bytes.len());
            let b = bytes[i];
            if width > 1 {
                out.extend_from_slice(&bytes[i..end]);
            } else {
                out.push(if (0x20..=0x7e).contains(&b) { b } else { 0x20 });
            }
            i = end;
        }
        out
    }

    pub fn append_text_with_codec(&mut self, codec: yu_format::Codec, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        self.bytes.extend_from_slice(bytes);
        let wait = self.wait_ms as i32;
        let mut i = 0;
        while i < bytes.len() {
            let unit_len = if codec == yu_format::Codec::Utf8 {
                codec.unit_len_at(bytes, i).max(1)
            } else {
                1 + usize::from(codec.is_lead(bytes[i]))
            };
            let lead = unit_len > 1;
            let delay = if lead { wait } else { wait / 2 };
            self.flags.push(if lead { flag::FULL } else { flag::HALF });
            self.cells.push(TextCell {
                width: self.font.sx.clamp(0, 0x100) as i16,
                height: self.font.sy.clamp(0, 0x100) as i16,
                delay: delay as i16,
                fg: self.font.color,
                bg: self.font.color2,
                antialias: self.font.antialias,
                gradation: self.font.gradation,
                bold: self.font.bold,
            });
            i += unit_len;
        }
    }

    pub fn push_flag(&mut self, byte: u8) {
        self.flags.push(byte);
        self.cells.push(TextCell::default());
    }

    pub fn push_flag_sized(&mut self, byte: u8) {
        self.flags.push(byte);
        self.cells.push(TextCell {
            width: self.font.sx.clamp(0, 0x100) as i16,
            height: self.font.sy.clamp(0, 0x100) as i16,
            ..TextCell::default()
        });
    }

    pub fn reset_surface_epoch(&mut self) {
        self.page_clear_seq = self.page_clear_seq.wrapping_add(1);
        self.steps.clear();
    }

    pub fn clear(&mut self) {
        self.reset_pending();
        self.clear_pending = false;
        self.clear_seq = self.clear_seq.wrapping_add(1);
    }

    pub fn consume_clear_request(&mut self) {
        if self.clear_pending {
            self.reset_pending();
            self.clear_pending = false;
        }
    }

    pub(crate) fn reset_pending(&mut self) {
        self.bytes.clear();
        self.flags.clear();
        self.cells.clear();
        self.reveal_flags = 0;
        self.reveal_bytes = 0;
        self.timer_reset = true;
    }

    #[must_use]
    pub fn line_complete(&self) -> bool {
        self.reveal_flags >= self.flags.len()
    }

    pub fn advance_reveal(&mut self, now_ms: u32, click: bool, skip: bool) -> Option<u8> {
        if self.output_mode != 1 {
            return None;
        }

        self.window?;
        self.apply_advance(skip);
        let bad = self.layout(now_ms);
        self.apply_advance(click || skip);
        if bad.is_none() && self.line_complete() && self.reveal_flags > 0 {
            self.clear_pending = true;
        }
        bad
    }

    pub(crate) fn apply_advance(&mut self, advance: bool) {
        if !advance {
            return;
        }
        if self.click {
            self.timer_reset = true;
            self.click = false;
            self.reveal_flags = self.reveal_flags.saturating_add(1);
        } else if !self.line_complete() {
            self.skip_mode = true;
        }
    }

    pub(crate) fn layout(&mut self, now_ms: u32) -> Option<u8> {
        loop {
            if self.reveal_flags >= self.flags.len() {
                self.skip_mode = false;
                return None;
            }
            if self.timer_reset {
                self.timer_reset = false;
                self.last_char_ms = now_ms;
            }
            let idx = self.reveal_flags;
            match self.flags[idx] {
                flag::HALF | flag::FULL => {
                    if !self.timing_gate(now_ms) {
                        return None;
                    }
                    if self.wrap_or_stop() {
                        self.reveal_flags += 1;
                        continue;
                    }
                    if !self.draw_current() {
                        return None;
                    }
                    self.reveal_flags += 1;
                }

                flag::CLICK => {
                    self.click = true;
                    self.skip_mode = false;
                    return None;
                }

                flag::END => self.reveal_flags += 1,

                flag::PAGE | flag::CLICK_PAGE => {
                    self.cursor_x = 0;
                    self.cursor_y = 0;
                    self.page_clear_seq = self.page_clear_seq.wrapping_add(1);
                    self.steps.clear();
                    self.steps.push(TextStep::PageClear);
                    self.reveal_flags += 1;
                }

                flag::RETURN | flag::CLICK_RETURN => {
                    self.cursor_x = 0;
                    self.cursor_y += i64::from(self.cell(idx).height);
                    self.reveal_flags += 1;
                }
                other => return Some(other),
            }
        }
    }

    pub(crate) fn timing_gate(&mut self, now_ms: u32) -> bool {
        if self.skip_mode || self.reveal_bytes == 0 {
            return true;
        }
        let delay = i32::from(self.cell(self.reveal_flags).delay) as u32;
        if now_ms.wrapping_sub(self.last_char_ms) < delay {
            return false;
        }
        self.last_char_ms = self.last_char_ms.wrapping_add(delay);
        true
    }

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
        if full {
            sx
        } else {
            sx / 2
        }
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
            self.codec
                .unit_len_at(&self.bytes, self.reveal_bytes)
                .max(1)
        } else {
            1 + usize::from(self.flags[idx] == flag::FULL)
        };
        self.draw_span(len, idx)
    }

    pub(crate) fn wrap_or_stop(&mut self) -> bool {
        let Some((win_w, win_h)) = self.window else {
            return true;
        };
        let idx = self.reveal_flags;
        if self.reveal_bytes > self.bytes.len() {
            self.reveal_bytes = self.bytes.len();
        }
        let cur = self.cell(idx);
        let next_h = i64::from(self.cell(idx.saturating_add(1)).height);

        if win_h <= self.cursor_y + 2 + next_h {
            self.reveal_bytes = self.bytes.len();
            return true;
        }

        let w = if self.codec == yu_format::Codec::Utf8 {
            Self::advance(&cur, self.flags[idx] == flag::FULL).max(0)
        } else {
            i64::from(cur.width)
        };
        if self.cursor_x + 2 + w >= win_w {
            return self.wrap_line(idx);
        }
        if self.cursor_x + 2 + 2 * w < win_w {
            if win_w <= self.cursor_x + 2 + 4 * w && self.flags[idx] == flag::FULL {
                if self.bytes_at(self.reveal_bytes) == KINSOKU_PAIR_HEAD
                    && self.flags.get(idx + 2) == Some(&flag::FULL)
                    && self.bytes_at(self.reveal_bytes + 2) == KINSOKU_PAIR_TAIL
                {
                    let _ = self.draw_span(2, idx);
                    let _ = self.draw_span(2, idx);
                    return true;
                }
                if KINSOKU_LINE_END.contains(&self.bytes_at(self.reveal_bytes)) {
                    return self.wrap_line(idx);
                }
            }
            return false;
        }

        if self.flags[idx] == flag::FULL
            && KINSOKU_LINE_START.contains(&self.bytes_at(self.reveal_bytes))
        {
            let _ = self.draw_span(2, idx);
            return true;
        }
        self.wrap_line(idx)
    }

    pub(crate) fn wrap_line(&mut self, idx: usize) -> bool {
        let Some((_, win_h)) = self.window else {
            return true;
        };
        self.cursor_x = 0;
        self.cursor_y += i64::from(self.cell(idx).height);
        let next_h = i64::from(self.cell(idx.saturating_add(1)).height);
        if win_h <= self.cursor_y + 2 + next_h {
            self.reveal_bytes = self.bytes.len();
            return true;
        }
        false
    }

    pub fn set_output_mode(&mut self, v: i64) {
        self.output_mode = v as u8;
    }

    pub fn set_button(slot: &mut i64, v: i64) {
        *slot = if v == 0 { 0x3ff } else { v };
    }

    #[must_use]
    pub fn font_param(&self, name: &str) -> Option<i64> {
        Some(match name {
            "SX" => i64::from(self.font.sx),
            "SY" => i64::from(self.font.sy),
            "COLOR" => i64::from(self.font.color),
            "COLOR2" => i64::from(self.font.color2),
            "ANTIALIASING" => i64::from(self.font.antialias),
            "GRADATION" => i64::from(self.font.gradation),
            "BOLD" => i64::from(self.font.bold),
            "DRAWMODE" => i64::from(self.font.draw_mode),
            "BNO" => i64::from(self.font.bno),
            _ => return None,
        })
    }

    pub fn apply_font_param(&mut self, name: &str, value: i64) {
        match name {
            "SX" => self.font.sx = value.clamp(0, 0x100) as i32,
            "SY" => self.font.sy = value.clamp(0, 0x100) as i32,
            "COLOR" => self.font.color = (value as u32) & 0x00ff_ffff,
            "COLOR2" => self.font.color2 = (value as u32) & 0x00ff_ffff,
            "ANTIALIASING" => self.font.antialias = value as u8,
            "GRADATION" => self.font.gradation = value.clamp(0, 8) as u8,
            "BOLD" => self.font.bold = value as u8,
            "DRAWMODE" => self.font.draw_mode = value.clamp(0, 1) as u8,
            "BNO" => self.font.bno = value as u8,
            _ => {}
        }
    }
}
