use crate::input::code_of_button_name;
use crate::input::state::InputState;

impl InputState {
    pub fn counter(&self, button: &str) -> i64 {
        code_of_button_name(button)
            .and_then(|code| self.counters.get(&code).map(|c| c.value))
            .unwrap_or(0)
    }

    pub fn counter_code(&self, code: i64) -> i64 {
        u16::try_from(code)
            .ok()
            .and_then(|code| self.counters.get(&code).map(|c| c.value))
            .unwrap_or(0)
    }

    pub fn count(&self, button: &str) -> i64 {
        code_of_button_name(button)
            .and_then(|code| self.counts.get(&code).copied())
            .unwrap_or(0)
    }

    pub fn count_code(&self, code: u16) -> i64 {
        self.counts.get(&code).copied().unwrap_or(0)
    }

    pub fn any_counter(&self) -> i64 {
        self.counters.get(&0).map(|c| c.value).unwrap_or(0)
    }

    pub fn inp(&self, index: i64) -> Result<i64, yu_diag::Diag> {
        if index <= 0 {
            return Ok(0);
        }
        Ok(self.counter_code(index))
    }

    pub fn code_value(&self, id: u16, default: u16) -> i64 {
        *self.code_overrides.get(&id).unwrap_or(&(default as i64))
    }

    pub fn set_code(&mut self, id: u16, value: i64) {
        self.code_overrides.insert(id, value);
    }

    pub fn text_advance_requested(&self, click_buttons: &[i64; 4], skip_buttons: &[i64; 4]) -> bool {
        self.text_click_requested(click_buttons) || self.text_skip_requested(skip_buttons)
    }

    pub fn text_click_requested(&self, click_buttons: &[i64; 4]) -> bool {
        click_buttons
            .iter()
            .any(|code| *code > 0 && *code != 0x3ff && self.counter_code(*code) == 1)
    }

    pub fn text_skip_requested(&self, skip_buttons: &[i64; 4]) -> bool {
        skip_buttons
            .iter()
            .any(|code| *code > 0 && *code != 0x3ff && self.counter_code(*code) > 0)
    }

    pub fn pad_counter(&self, code: i64, is_num: bool) -> i64 {
        let code = u16::try_from(code).unwrap_or(u16::MAX);
        if is_num {
            self.counts.get(&code).copied().unwrap_or(0)
        } else {
            self.counters.get(&code).map(|c| c.value).unwrap_or(0)
        }
    }

    pub fn set_pad_counter(&mut self, code: i64, value: i64, is_num: bool) {
        let Ok(code) = u16::try_from(code) else {
            return;
        };
        if is_num {
            self.counts.insert(code, value);
        } else {
            self.counters.entry(code).or_default().write(value);
        }
    }

    pub fn set_counter(&mut self, button: &str, value: i64) {
        if let Some(code) = code_of_button_name(button) {
            self.counters.entry(code).or_default().write(value);
        }
    }

    pub fn set_counter_code(&mut self, code: i64, value: i64) {
        let Ok(code) = u16::try_from(code) else {
            return;
        };
        if code == 0 {
            return;
        }
        self.counters.entry(code).or_default().write(value);
    }

    pub fn counter_codes(&self) -> impl Iterator<Item = u16> + '_ {
        self.counters.keys().copied()
    }
}
