use super::*;
#[derive(Clone, Debug)]
pub struct InputState {
    pub(crate) counters: BTreeMap<u16, Counter>,
    pub(crate) counts: BTreeMap<u16, i64>,
    pub(crate) settings: InputSettings,

    pub(crate) prev: Rc<InputFrame>,
    pub(crate) current: Rc<InputFrame>,

    pub(crate) empty_frame: Rc<InputFrame>,

    pub(crate) button_codes: FxHashMap<String, Option<u16>>,

    pub(crate) keylast: i64,
    pub(crate) mouselast: i64,

    pub(crate) code_overrides: BTreeMap<u16, i64>,
}

impl Default for InputState {
    fn default() -> Self {
        Self::new()
    }
}

impl InputState {
    pub fn new() -> Self {
        let mut counters = BTreeMap::new();

        counters.insert(0, Counter::default());

        for code in 1..=7u16 {
            counters.insert(code, Counter::default());
        }

        for &(_, code) in BUTTON_CODE_ABI {
            counters.entry(code).or_insert_with(Counter::default);
        }
        Self {
            counters,
            counts: BTreeMap::new(),
            settings: InputSettings::default(),
            prev: Rc::new(InputFrame::default()),
            current: Rc::new(InputFrame::default()),
            empty_frame: Rc::new(InputFrame::default()),
            button_codes: FxHashMap::default(),
            keylast: 0,
            mouselast: 0,
            code_overrides: BTreeMap::new(),
        }
    }

    pub fn settings(&self) -> &InputSettings {
        &self.settings
    }

    pub fn settings_mut(&mut self) -> &mut InputSettings {
        &mut self.settings
    }

    pub fn apply_input(&mut self, key: Option<bool>, pad: Option<bool>, mouse: Option<bool>) {
        if let Some(v) = key {
            self.settings.keyboard = v;
        }
        if let Some(v) = pad {
            self.settings.pad = v;
        }
        if let Some(v) = mouse {
            self.settings.mouse = v;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn apply_mouse(
        &mut self,
        mode: Option<i64>,
        time_ms: Option<i64>,
        move_reactive: Option<i64>,
        click_reactive: Option<i64>,
        wheel_reactive: Option<i64>,
        cursor: Option<i64>,
        x: Option<i64>,
        y: Option<i64>,
        hx: Option<i64>,
        hy: Option<i64>,
        id: Option<&[u8]>,
    ) {
        if let Some(v) = mode {
            if (0..=2).contains(&v) {
                self.settings.mouse_mode = v as u8;
            }
        }
        if let Some(v) = time_ms {
            self.settings.mouse_time_ms = i64::from(v as i32);
        }
        if let Some(v) = move_reactive {
            self.settings.move_reactive = v as u8 != 0;
        }
        if let Some(v) = click_reactive {
            self.settings.click_reactive = v as u8 != 0;
        }
        if let Some(v) = wheel_reactive {
            self.settings.wheel_reactive = v as u8 != 0;
        }
        if let Some(v) = cursor {
            self.settings.cursor = if (1..=13).contains(&v) { v } else { 0 };
        }
        if let Some(v) = hx {
            self.settings.cursor_hotspot.0 = i64::from(v as u16);
        }
        if let Some(v) = hy {
            self.settings.cursor_hotspot.1 = i64::from(v as u16);
        }
        if let Some(v) = id {
            self.settings.cursor_id = v.to_vec();
        }
        if x.is_some() || y.is_some() {
            self.settings.cursor_warp = Some((x, y));
            let current = Rc::make_mut(&mut self.current);
            if let Some(v) = x {
                current.cursor.0 = i64::from(v as i32);
            }
            if let Some(v) = y {
                current.cursor.1 = i64::from(v as i32);
            }
        }
    }

    pub fn take_cursor_warp(&mut self) -> Option<(Option<i64>, Option<i64>)> {
        self.settings.cursor_warp.take()
    }

    pub fn advance(&mut self, frame: u64, timeline: &InputTimeline) {
        let now = timeline
            .effective_shared(frame)
            .unwrap_or_else(|| Rc::clone(&self.empty_frame));

        let mut down = DownSet::default();
        for name in now.pressed.iter().chain(now.pulses.iter()) {
            if let Some(code) = self.resolve_button_code(name) {
                down.insert(code);
            }
        }

        let any_down = self.counters.iter().any(|(code, _)| {
            source_of_code(*code) == InputSource::Keyboard && *code != 0 && down.contains(*code)
        });

        let keyboard = self.settings.keyboard;
        let mouse = self.settings.mouse;
        let pad = self.settings.pad;
        for (code, counter) in self.counters.iter_mut() {
            let source = source_of_code(*code);
            let allowed = match source {
                InputSource::Keyboard => keyboard,
                InputSource::Mouse => mouse,
                InputSource::Pad => pad,
            };
            if !allowed {
                continue;
            }
            let pressed = if *code == 0 {
                any_down
            } else {
                down.contains(*code)
            };
            let rising = pressed && !counter.down;
            counter.step(pressed);
            if rising {
                *self.counts.entry(*code).or_insert(0) += 1;
                match source {
                    InputSource::Keyboard => self.keylast = i64::from(*code),

                    InputSource::Mouse if matches!(*code, 1 | 2 | 4) => {
                        self.mouselast = i64::from(*code)
                    }
                    _ => {}
                }
            }
        }
        self.prev = Rc::clone(&self.current);
        self.current = now;
    }

    pub(crate) fn resolve_button_code(&mut self, name: &str) -> Option<u16> {
        if let Some(hit) = self.button_codes.get(name) {
            return *hit;
        }
        let code = code_of_button_name(name);
        self.button_codes.insert(name.to_string(), code);
        code
    }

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

    pub fn text_advance_requested(
        &self,
        click_buttons: &[i64; 4],
        skip_buttons: &[i64; 4],
    ) -> bool {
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

    pub fn cursor(&self) -> (i64, i64) {
        self.current.cursor
    }

    pub fn set_cursor(&mut self, x: i64, y: i64) {
        Rc::make_mut(&mut self.current).cursor = (x, y);
    }

    pub fn keylast(&self) -> i64 {
        self.keylast
    }

    pub fn mouselast(&self) -> i64 {
        self.mouselast
    }

    pub fn set_last(&mut self, key: bool, value: i64) {
        if key {
            self.keylast = value;
        } else {
            self.mouselast = value;
        }
    }

    pub fn current(&self) -> &InputFrame {
        self.current.as_ref()
    }

    pub fn previous(&self) -> &InputFrame {
        self.prev.as_ref()
    }

    pub fn counter_codes(&self) -> impl Iterator<Item = u16> + '_ {
        self.counters.keys().copied()
    }
}
