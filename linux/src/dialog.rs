use yu_format::text::TunnelTable;
use yu_vm::dialog::DialogButtons;
use yu_vm::dialog::DialogRequest;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogOutcome {
    pub button: u8,
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogButton {
    pub ordinal: u8,
    pub label: String,
}

pub fn button_labels(buttons: DialogButtons) -> [&'static str; 3] {
    match buttons {
        DialogButtons::Ok => ["OK", "", ""],
        DialogButtons::OkCancel => ["OK", "Cancel", ""],
        DialogButtons::YesNo => ["Yes", "No", ""],
        DialogButtons::YesNoCancel => ["Yes", "No", "Cancel"],
    }
}

fn slice_text(chars: &[(char, u32)], start: usize, end: usize) -> String {
    chars[start..end].iter().map(|(c, _)| *c).collect()
}

pub fn wrap_text<F>(text: &str, max_width: u32, measure: &F) -> Vec<String>
where
    F: Fn(char) -> u32,
{
    let limit = max_width.max(1);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let chars: Vec<(char, u32)> = paragraph
            .chars()
            .filter(|&c| c != '\r')
            .map(|c| (c, measure(c)))
            .collect();
        if chars.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut start = 0usize;
        while start < chars.len() {
            while start < chars.len() && chars[start].0 == ' ' && !lines.is_empty() {
                start += 1;
            }
            if start >= chars.len() {
                break;
            }
            let mut width = 0u32;
            let mut cursor = start;
            let mut last_space: Option<usize> = None;
            while cursor < chars.len() {
                let w = chars[cursor].1;
                if cursor > start && width.saturating_add(w) > limit {
                    break;
                }
                width = width.saturating_add(w);
                if chars[cursor].0 == ' ' {
                    last_space = Some(cursor);
                }
                cursor += 1;
            }
            if cursor >= chars.len() {
                lines.push(slice_text(&chars, start, chars.len()));
                break;
            }
            let end = if chars[cursor].0 != ' ' && last_space.is_some_and(|s| s > start) {
                last_space.unwrap_or(cursor)
            } else {
                cursor
            };
            let end = end.max(start + 1);
            lines.push(slice_text(&chars, start, end));
            start = end;
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

#[derive(Debug, Clone)]
pub struct DialogModel {
    pub id: u64,
    pub caption: String,
    pub body_text: String,
    pub buttons: Vec<DialogButton>,
    pub selected: usize,
    pub input_enabled: bool,
    pub input_limit: u32,
    pub input_text: String,
    pub preedit: String,
    pub cursor: usize,
    pub default_button: u8,
    pub cancel_button: u8,
}

impl DialogModel {
    pub fn from_request(
        request: &DialogRequest,
        tunnel: Option<&TunnelTable>,
        max_body_width: u32,
        measure: &impl Fn(char) -> u32,
    ) -> Self {
        let texts =
            yu_host::dialog::decode_dialog_texts(tunnel, &request.caption, &request.text, &request.default_input);
        let count = request.buttons.count().max(1);
        let labels = button_labels(request.buttons);
        let mut buttons = Vec::new();
        for (idx, label) in labels.iter().enumerate() {
            if label.is_empty() {
                continue;
            }
            buttons.push(DialogButton {
                ordinal: (idx + 1) as u8,
                label: (*label).to_string(),
            });
        }
        let default_button = request.default_button.max(1).min(count).min(buttons.len() as u8).max(1);
        let selected = usize::from(default_button.saturating_sub(1)).min(buttons.len().saturating_sub(1));
        let cancel_button = buttons
            .iter()
            .find(|b| b.label.eq_ignore_ascii_case("cancel"))
            .map_or_else(|| buttons.last().map_or(default_button, |b| b.ordinal), |b| b.ordinal);
        let input_text: String = texts
            .default_input
            .chars()
            .filter(|c| *c != '\r' && *c != '\n')
            .collect();
        let cursor = input_text.len();
        Self {
            id: request.id,
            caption: texts.caption,
            body_text: wrap_text(&texts.text, max_body_width, measure).join("\n"),
            buttons,
            selected,
            input_enabled: request.input,
            input_limit: request.input_limit,
            input_text,
            preedit: String::new(),
            cursor,
            default_button,
            cancel_button,
        }
    }

    pub fn body_lines(&self) -> Vec<&str> {
        self.body_text.split('\n').collect()
    }

    pub fn set_preedit(&mut self, text: String) {
        self.preedit = text;
    }

    fn char_limit(&self) -> usize {
        if self.input_limit == 0 {
            usize::MAX
        } else {
            usize::try_from(self.input_limit).unwrap_or(usize::MAX)
        }
    }

    fn prev_boundary(&self) -> usize {
        let mut idx = self.cursor.saturating_sub(1).min(self.input_text.len());
        while idx > 0 && !self.input_text.is_char_boundary(idx) {
            idx -= 1;
        }
        idx
    }

    fn next_boundary(&self) -> usize {
        if self.cursor >= self.input_text.len() {
            return self.input_text.len();
        }
        let mut idx = self.cursor + 1;
        while idx < self.input_text.len() && !self.input_text.is_char_boundary(idx) {
            idx += 1;
        }
        idx
    }

    pub fn insert_text(&mut self, text: &str) {
        if !self.input_enabled {
            return;
        }
        self.preedit.clear();
        let limit = self.char_limit();
        for ch in text.chars() {
            if ch == '\r' || ch == '\n' || ch.is_control() {
                continue;
            }
            if self.input_text.chars().count() >= limit {
                break;
            }
            self.input_text.insert(self.cursor, ch);
            self.cursor += ch.len_utf8();
        }
    }

    pub fn backspace(&mut self) {
        if !self.input_enabled {
            return;
        }
        self.preedit.clear();
        if self.cursor == 0 {
            return;
        }
        let prev = self.prev_boundary();
        self.input_text.replace_range(prev..self.cursor, "");
        self.cursor = prev;
    }

    pub fn delete_forward(&mut self) {
        if !self.input_enabled {
            return;
        }
        self.preedit.clear();
        if self.cursor >= self.input_text.len() {
            return;
        }
        let next = self.next_boundary();
        self.input_text.replace_range(self.cursor..next, "");
    }

    pub fn move_left(&mut self) {
        self.cursor = self.prev_boundary();
    }

    pub fn move_right(&mut self) {
        self.cursor = self.next_boundary();
    }

    pub fn move_home(&mut self) {
        self.cursor = 0;
    }

    pub fn move_end(&mut self) {
        self.cursor = self.input_text.len();
    }

    pub fn select_next(&mut self) {
        if !self.buttons.is_empty() {
            self.selected = (self.selected + 1) % self.buttons.len();
        }
    }

    pub fn select_prev(&mut self) {
        if !self.buttons.is_empty() {
            self.selected = if self.selected == 0 {
                self.buttons.len() - 1
            } else {
                self.selected - 1
            };
        }
    }

    pub fn outcome(&self) -> DialogOutcome {
        let button = self
            .buttons
            .get(self.selected)
            .map_or(self.default_button, |b| b.ordinal);
        self.outcome_for(button)
    }

    pub fn cancel_outcome(&self) -> DialogOutcome {
        self.outcome_for(self.cancel_button)
    }

    pub fn close_outcome(&self) -> DialogOutcome {
        self.outcome_for(self.cancel_button)
    }

    fn outcome_for(&self, button: u8) -> DialogOutcome {
        DialogOutcome {
            button,
            text: if self.input_enabled {
                Some(self.input_text.clone())
            } else {
                None
            },
        }
    }
}

pub fn button_rects(
    dialog_w: u32,
    dialog_h: u32,
    count: usize,
    margin: u32,
    gap: u32,
    button_h: u32,
) -> Vec<(u32, u32, u32, u32)> {
    if count == 0 {
        return Vec::new();
    }
    let total_w = dialog_w.saturating_sub(margin.saturating_mul(2));
    let gaps = gap.saturating_mul(count.saturating_sub(1) as u32);
    let item_w = total_w.saturating_sub(gaps) / (count as u32).max(1);
    let y = dialog_h.saturating_sub(margin.saturating_add(button_h));
    (0..count)
        .map(|i| {
            let x = margin + (item_w.saturating_add(gap)) * (i as u32);
            (x, y, item_w, button_h)
        })
        .collect()
}

pub fn hit_test_rect(rects: &[(u32, u32, u32, u32)], x: f64, y: f64) -> Option<usize> {
    rects.iter().position(|(rx, ry, rw, rh)| {
        x >= f64::from(*rx) && x < f64::from(*rx + *rw) && y >= f64::from(*ry) && y < f64::from(*ry + *rh)
    })
}
