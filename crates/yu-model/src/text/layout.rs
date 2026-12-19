use crate::text::KINSOKU_LINE_END;
use crate::text::KINSOKU_LINE_START;
use crate::text::KINSOKU_PAIR_HEAD;
use crate::text::KINSOKU_PAIR_TAIL;
use crate::text::TextStep;
use crate::text::flag;
use crate::text::state::TextState;

impl TextState {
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

        if self.flags[idx] == flag::FULL && KINSOKU_LINE_START.contains(&self.bytes_at(self.reveal_bytes)) {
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
}
