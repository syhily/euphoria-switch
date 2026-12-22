use std::collections::BTreeMap;
use std::rc::Rc;

use rustc_hash::FxHashMap;

use crate::input::Counter;
use crate::input::DownSet;
use crate::input::InputFrame;
use crate::input::InputTimeline;
use crate::input::button_code_abi::BUTTON_CODE_ABI;
use crate::input::code_of_button_name;
use crate::input::settings::InputSettings;
use crate::input::settings::InputSource;
use crate::input::settings::source_of_code;

#[derive(Clone, Copy, Debug, Default)]
pub struct MouseSettingsPatch<'a> {
    pub mode: Option<i64>,
    pub time_ms: Option<i64>,
    pub move_reactive: Option<i64>,
    pub click_reactive: Option<i64>,
    pub wheel_reactive: Option<i64>,
    pub cursor: Option<i64>,
    pub x: Option<i64>,
    pub y: Option<i64>,
    pub hx: Option<i64>,
    pub hy: Option<i64>,
    pub id: Option<&'a [u8]>,
}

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

    pub(crate) code_overrides: rustc_hash::FxHashMap<u16, i64>,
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
            code_overrides: rustc_hash::FxHashMap::default(),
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

    pub fn apply_mouse(&mut self, patch: MouseSettingsPatch<'_>) {
        let MouseSettingsPatch {
            mode,
            time_ms,
            move_reactive,
            click_reactive,
            wheel_reactive,
            cursor,
            x,
            y,
            hx,
            hy,
            id,
        } = patch;
        if let Some(v) = mode
            && (0..=2).contains(&v)
        {
            self.settings.mouse_mode = v as u8;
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
        let mut repressed = DownSet::default();
        for name in now.repressed.iter() {
            if let Some(code) = self.resolve_button_code(name) {
                repressed.insert(code);
            }
        }

        let any_down = self
            .counters
            .iter()
            .any(|(code, _)| source_of_code(*code) == InputSource::Keyboard && *code != 0 && down.contains(*code));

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
            if repressed.contains(*code) {
                counter.down = false;
            }
            let pressed = if *code == 0 { any_down } else { down.contains(*code) };
            let rising = pressed && !counter.down;
            counter.step(pressed);
            if rising {
                *self.counts.entry(*code).or_insert(0) += 1;
                match source {
                    InputSource::Keyboard => self.keylast = i64::from(*code),

                    InputSource::Mouse if matches!(*code, 1 | 2 | 4) => self.mouselast = i64::from(*code),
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
}
