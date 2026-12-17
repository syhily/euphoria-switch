use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use rustc_hash::FxHashMap;

pub type ButtonName = String;

#[derive(Clone, Debug, Default)]
pub struct InputBinding {
    key_ids: BTreeMap<ButtonName, u16>,

    count_ids: BTreeMap<ButtonName, u16>,

    inp_id: Option<u16>,

    keylast_id: Option<u16>,
    mouselast_id: Option<u16>,

    any_id: Option<u16>,

    inp_len: usize,

    code_ids: BTreeMap<u16, u16>,

    key_code_by_id: Vec<Option<u16>>,

    count_code_by_id: Vec<Option<u16>>,
}

impl InputBinding {
    pub fn from_sysvars(sysvars: &crate::sysvar_abi::SysVarTable) -> Self {
        let mut b = InputBinding {
            key_code_by_id: vec![None; sysvars.decls.len()],
            count_code_by_id: vec![None; sysvars.decls.len()],
            ..InputBinding::default()
        };
        for (id, decl) in sysvars.decls.iter().enumerate() {
            let id = id as u16;
            let name = decl.name.as_str();
            match name {
                "_INP" => {
                    b.inp_id = Some(id);
                    b.inp_len = decl.dims.first().copied().unwrap_or(0) as usize;
                }
                "_KEYLAST" => b.keylast_id = Some(id),
                "_MOUSELAST" => b.mouselast_id = Some(id),
                "_KEY_ANY" => b.any_id = Some(id),
                _ => {
                    if let Some(rest) = name.strip_prefix("_CODE_") {
                        if let Some(code) = button_code(rest) {
                            b.code_ids.insert(id, code);
                        }
                    } else if let Some(rest) = name.strip_prefix("_KEYNUM_") {
                        b.count_ids.insert(format!("KEY_{rest}"), id);
                        b.count_code_by_id[id as usize] = button_code(rest);
                    } else if let Some(rest) = name.strip_prefix("_MOUSENUM_") {
                        let button = format!("MOUSE_{rest}");
                        b.count_ids.insert(button.clone(), id);
                        b.count_code_by_id[id as usize] = button_code(&button);
                    } else if let Some(rest) = name.strip_prefix("_KEY_") {
                        b.key_ids.insert(format!("KEY_{rest}"), id);
                        b.key_code_by_id[id as usize] = button_code(rest);
                    } else if let Some(rest) = name.strip_prefix("_MOUSE_") {
                        if is_mouse_button(rest) {
                            let button = format!("MOUSE_{rest}");
                            b.key_ids.insert(button.clone(), id);
                            b.key_code_by_id[id as usize] = button_code(&button);
                        }
                    }
                }
            }
        }
        b
    }

    pub fn key_id(&self, button: &str) -> Option<u16> {
        self.key_ids.get(button).copied()
    }

    pub fn button_of_id(&self, id: u16) -> Option<&str> {
        self.key_ids
            .iter()
            .find(|(_, &v)| v == id)
            .map(|(k, _)| k.as_str())
    }

    pub fn count_id(&self, button: &str) -> Option<u16> {
        self.count_ids.get(button).copied()
    }

    pub fn inp_id(&self) -> Option<u16> {
        self.inp_id
    }

    pub fn inp_len(&self) -> usize {
        self.inp_len
    }

    pub fn keylast_id(&self) -> Option<u16> {
        self.keylast_id
    }

    pub fn mouselast_id(&self) -> Option<u16> {
        self.mouselast_id
    }

    pub fn any_id(&self) -> Option<u16> {
        self.any_id
    }

    pub fn code_of_id(&self, id: u16) -> Option<u16> {
        self.code_ids.get(&id).copied()
    }

    pub fn key_code_of_id(&self, id: u16) -> Option<u16> {
        self.key_code_by_id.get(usize::from(id)).copied().flatten()
    }

    pub fn count_code_of_id(&self, id: u16) -> Option<u16> {
        self.count_code_by_id
            .get(usize::from(id))
            .copied()
            .flatten()
    }

    pub fn buttons(&self) -> impl Iterator<Item = &str> {
        self.key_ids.keys().map(|s| s.as_str())
    }
}

fn is_mouse_button(rest: &str) -> bool {
    let base = rest.trim_start_matches("NUM_");
    let mut chars = base.chars();
    matches!(
        chars.next(),
        Some('L') | Some('R') | Some('M') | Some('U') | Some('D')
    ) && chars.all(|c| c.is_ascii_digit())
}

static BUTTON_CODE_ABI: &[(&str, u16)] = &[
    ("MOUSE_L", 1),
    ("MOUSE_R", 2),
    ("MOUSE_M", 4),
    ("MOUSE_U", 5),
    ("MOUSE_D", 6),
    ("A", 65),
    ("B", 66),
    ("C", 67),
    ("D", 68),
    ("E", 69),
    ("F", 70),
    ("G", 71),
    ("H", 72),
    ("I", 73),
    ("J", 74),
    ("K", 75),
    ("L", 76),
    ("M", 77),
    ("N", 78),
    ("O", 79),
    ("P", 80),
    ("Q", 81),
    ("R", 82),
    ("S", 83),
    ("T", 84),
    ("U", 85),
    ("V", 86),
    ("W", 87),
    ("X", 88),
    ("Y", 89),
    ("Z", 90),
    ("0", 48),
    ("1", 49),
    ("2", 50),
    ("3", 51),
    ("4", 52),
    ("5", 53),
    ("6", 54),
    ("7", 55),
    ("8", 56),
    ("9", 57),
    ("F1", 112),
    ("F2", 113),
    ("F3", 114),
    ("F4", 115),
    ("F5", 116),
    ("F6", 117),
    ("F7", 118),
    ("F8", 119),
    ("F9", 120),
    ("F10", 121),
    ("F11", 122),
    ("F12", 123),
    ("F13", 124),
    ("F14", 125),
    ("F15", 126),
    ("F16", 127),
    ("F17", 128),
    ("F18", 129),
    ("F19", 130),
    ("F20", 131),
    ("F21", 132),
    ("F22", 133),
    ("F23", 134),
    ("F24", 135),
    ("NUM0", 96),
    ("NUM1", 97),
    ("NUM2", 98),
    ("NUM3", 99),
    ("NUM4", 100),
    ("NUM5", 101),
    ("NUM6", 102),
    ("NUM7", 103),
    ("NUM8", 104),
    ("NUM9", 105),
    ("NUMADD", 107),
    ("NUMSUB", 109),
    ("NUMMUL", 106),
    ("NUMDIV", 111),
    ("NUMDEC", 110),
    ("BS", 8),
    ("TAB", 9),
    ("ENTER", 13),
    ("SPACE", 32),
    ("SHIFT", 16),
    ("CTRL", 17),
    ("ALT", 18),
    ("LEFT", 37),
    ("RIGHT", 39),
    ("UP", 38),
    ("DOWN", 40),
    ("INSERT", 45),
    ("DELETE", 46),
    ("HELP", 47),
    ("SCROLL", 145),
    ("NUMLOCK", 144),
    ("ESC", 27),
    ("PAGEUP", 33),
    ("PAGEDOWN", 34),
    ("HYPHEN", 189),
    ("HOME", 36),
    ("END", 35),
    ("CIRCUMFLEX", 222),
    ("YEN", 220),
    ("AT", 192),
    ("LEFTBRACKET", 219),
    ("SEMICOLON", 186),
    ("COLON", 186),
    ("RIGHTBRACKET", 221),
    ("COMMA", 188),
    ("PERIOD", 190),
    ("SLASH", 191),
    ("BACKSLASH", 226),
];

pub fn button_code(base: &str) -> Option<u16> {
    static BUTTON_CODE_MAP: std::sync::LazyLock<std::collections::HashMap<&str, u16>> =
        std::sync::LazyLock::new(|| {
            let mut map: std::collections::HashMap<&str, u16> =
                std::collections::HashMap::with_capacity(BUTTON_CODE_ABI.len());
            for &(name, code) in BUTTON_CODE_ABI {
                map.entry(name).or_insert(code);
            }
            map
        });
    let hit = |n: &str| BUTTON_CODE_MAP.get(n).copied();
    hit(base).or_else(|| {
        let trimmed = base.trim_end_matches(|c: char| c.is_ascii_digit());
        if trimmed.len() != base.len() {
            hit(trimmed)
        } else {
            None
        }
    })
}

pub const PAD_BASE: i64 = 384;

pub const PAD_STRIDE: i64 = 36;

pub const PAD_BUTTON_OFFSET: i64 = 4;

pub fn pad_dir_code(dir: i64, pad: i64) -> i64 {
    PAD_BASE + pad * PAD_STRIDE + dir
}

pub fn pad_button_code(pad: i64, button: i64) -> i64 {
    PAD_BASE + pad * PAD_STRIDE + PAD_BUTTON_OFFSET + button.rem_euclid(32)
}

pub fn button_of_code(code: i64) -> Option<String> {
    let code = u16::try_from(code).ok()?;
    BUTTON_CODE_ABI
        .iter()
        .find(|(_, c)| *c == code)
        .map(|(n, _)| {
            if n.starts_with("MOUSE") {
                (*n).to_string()
            } else {
                format!("KEY_{n}")
            }
        })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InputFrame {
    pub pressed: BTreeSet<ButtonName>,
    pub pulses: BTreeSet<ButtonName>,

    pub cursor: (i64, i64),
}

impl InputFrame {
    pub fn new(pressed: impl IntoIterator<Item = impl Into<ButtonName>>) -> Self {
        Self {
            pressed: pressed.into_iter().map(Into::into).collect(),
            pulses: BTreeSet::new(),
            cursor: (0, 0),
        }
    }

    pub fn with_cursor(mut self, x: i64, y: i64) -> Self {
        self.cursor = (x, y);
        self
    }

    pub fn with_pulse(mut self, button: impl Into<ButtonName>) -> Self {
        self.pulses.insert(button.into());
        self
    }

    pub fn is_pressed(&self, button: &str) -> bool {
        self.pressed.contains(button) || self.pulses.contains(button)
    }
}

#[derive(Clone, Debug, Default)]
pub struct InputTimeline {
    frames: BTreeMap<u64, Rc<InputFrame>>,
}

impl InputTimeline {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&mut self, frame: u64, frame_state: InputFrame) {
        self.frames.insert(frame, Rc::new(frame_state));
    }

    pub fn at(&self, frame: u64) -> Option<&InputFrame> {
        self.frames.get(&frame).map(Rc::as_ref)
    }

    pub fn effective(&self, frame: u64) -> InputFrame {
        self.effective_ref(frame).cloned().unwrap_or_default()
    }

    pub fn effective_ref(&self, frame: u64) -> Option<&InputFrame> {
        self.frames.range(..=frame).next_back().map(|(_, f)| &**f)
    }

    pub fn effective_shared(&self, frame: u64) -> Option<Rc<InputFrame>> {
        self.frames
            .range(..=frame)
            .next_back()
            .map(|(_, f)| Rc::clone(f))
    }

    pub fn prune_before(&mut self, frame: u64) {
        self.frames.retain(|at, _| *at >= frame);
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputSettings {
    pub keyboard: bool,

    pub mouse: bool,

    pub pad: bool,

    pub mouse_mode: u8,

    pub mouse_time_ms: i64,

    pub move_reactive: bool,

    pub click_reactive: bool,

    pub wheel_reactive: bool,

    pub cursor: i64,

    pub cursor_hotspot: (i64, i64),

    pub cursor_id: Vec<u8>,

    pub cursor_warp: Option<(Option<i64>, Option<i64>)>,
}

impl Default for InputSettings {
    fn default() -> Self {
        Self {
            keyboard: true,
            mouse: true,
            pad: true,

            mouse_mode: 1,
            mouse_time_ms: 2500,
            move_reactive: true,
            click_reactive: true,
            wheel_reactive: true,
            cursor: 0,
            cursor_hotspot: (0, 0),
            cursor_id: Vec::new(),
            cursor_warp: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputSource {
    Keyboard,
    Mouse,
    Pad,
}

pub fn source_of_code(code: u16) -> InputSource {
    if code == 0 {
        InputSource::Keyboard
    } else if code <= 7 {
        InputSource::Mouse
    } else if code >= PAD_BASE as u16 {
        InputSource::Pad
    } else {
        InputSource::Keyboard
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counter {
    pub value: i64,

    pub down: bool,
}

impl Counter {
    fn step(&mut self, down: bool) {
        self.value = match (self.down, down) {
            (false, false) => self.value.wrapping_sub(1),
            (false, true) => 1,
            (true, false) => -1,
            (true, true) => self.value.wrapping_add(1),
        };
        self.down = down;
    }

    fn write(&mut self, value: i64) {
        self.value = if self.down {
            if value > 0 {
                value
            } else {
                0
            }
        } else if value >= 0 {
            0
        } else {
            value
        };
    }
}

#[derive(Clone, Debug)]
pub struct InputState {
    counters: BTreeMap<u16, Counter>,
    counts: BTreeMap<u16, i64>,
    settings: InputSettings,

    prev: Rc<InputFrame>,
    current: Rc<InputFrame>,

    empty_frame: Rc<InputFrame>,

    button_codes: FxHashMap<String, Option<u16>>,

    keylast: i64,
    mouselast: i64,

    code_overrides: BTreeMap<u16, i64>,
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

    fn resolve_button_code(&mut self, name: &str) -> Option<u16> {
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

    pub fn inp(&self, index: i64) -> Result<i64, yu_log::Diag> {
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

#[derive(Default)]
struct DownSet {
    bits: [u64; 16],
    high: smallvec::SmallVec<[u16; 4]>,
}

impl DownSet {
    #[inline]
    fn insert(&mut self, code: u16) {
        let index = usize::from(code);
        if index < 1024 {
            self.bits[index >> 6] |= 1u64 << (index & 63);
        } else if !self.high.contains(&code) {
            self.high.push(code);
        }
    }

    #[inline]
    fn contains(&self, code: u16) -> bool {
        let index = usize::from(code);
        if index < 1024 {
            self.bits[index >> 6] & (1u64 << (index & 63)) != 0
        } else {
            self.high.contains(&code)
        }
    }
}

fn code_of_button_name(name: &str) -> Option<u16> {
    if let Some(rest) = name.strip_prefix("KEY_") {
        return button_code(rest);
    }
    if let Some(rest) = name.strip_prefix("MOUSE_") {
        return button_code(&format!("MOUSE_{rest}"));
    }
    if let Some(rest) = name.strip_prefix("PAD_") {
        return pad_code_of_name(rest);
    }
    button_code(name)
}

fn pad_code_of_name(rest: &str) -> Option<u16> {
    let (kind, rest) = rest.split_once(|c: char| c.is_ascii_digit())?;
    let number = rest
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>();
    let pad: i64 = number.parse().ok()?;
    let code = match kind {
        "UP" => pad_dir_code(0, pad),
        "DOWN" => pad_dir_code(1, pad),
        "LEFT" => pad_dir_code(2, pad),
        "RIGHT" => pad_dir_code(3, pad),
        "BUTTON" => {
            let (_, index) = rest.split_once('_')?;
            pad_button_code(pad, index.parse().ok()?)
        }
        _ => return None,
    };
    u16::try_from(code).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_frame_counter_matches_manual() {
        let mut tl = InputTimeline::new();
        tl.set(0, InputFrame::new(["KEY_Z"]));
        tl.set(2, InputFrame::new(std::iter::empty::<&str>()));
        let mut st = InputState::new();
        st.advance(0, &tl);
        assert_eq!(st.counter("KEY_Z"), 1, "pressed this frame = 1");
        st.advance(1, &tl);
        assert_eq!(st.counter("KEY_Z"), 2, "held = 2");
        st.advance(2, &tl);
        assert_eq!(st.counter("KEY_Z"), -1, "released this frame = -1");
        st.advance(3, &tl);
        assert_eq!(st.counter("KEY_Z"), -2, "keeps decrementing after release");
    }

    #[test]
    fn repress_after_release_restarts_at_one() {
        let mut tl = InputTimeline::new();
        tl.set(0, InputFrame::new(["KEY_Z"]));
        tl.set(1, InputFrame::new(std::iter::empty::<&str>()));
        tl.set(11, InputFrame::new(["KEY_Z"]));
        let mut st = InputState::new();
        for f in 0..=10 {
            st.advance(f, &tl);
        }
        assert_eq!(st.counter("KEY_Z"), -10, "10 frames after release = -10");
        st.advance(11, &tl);
        assert_eq!(
            st.counter("KEY_Z"),
            1,
            "a fresh press restarts counting from 1"
        );
        st.advance(12, &tl);
        assert_eq!(st.counter("KEY_Z"), 2, "still held = 2");
    }

    #[test]
    fn any_counter_positive_while_held() {
        let mut tl = InputTimeline::new();
        tl.set(0, InputFrame::new(["KEY_A", "KEY_B"]));
        let mut st = InputState::new();
        st.advance(0, &tl);
        assert!(st.any_counter() > 0);
    }

    #[test]
    fn timeline_pruning_keeps_current_and_future_frames() {
        let mut timeline = InputTimeline::new();
        timeline.set(1, InputFrame::new(["MOUSE_L"]));
        timeline.set(2, InputFrame::default());
        timeline.set(3, InputFrame::new(["KEY_ENTER"]));
        timeline.prune_before(2);
        assert_eq!(timeline.len(), 2);
        assert!(timeline.at(1).is_none());
        assert!(timeline.at(2).is_some());
        assert!(timeline.at(3).is_some());
    }

    #[test]
    fn text_advance_uses_configured_button_codes() {
        let mut tl = InputTimeline::new();
        tl.set(0, InputFrame::new(["KEY_ENTER"]));
        let mut st = InputState::new();
        st.advance(0, &tl);
        let click = [13, 0x3ff, 0x3ff, 0x3ff];
        let skip = [0x3ff; 4];
        assert!(
            st.text_advance_requested(&click, &skip),
            "ENTER is the click button by default"
        );
        let click = [1, 0x3ff, 0x3ff, 0x3ff];
        assert!(
            !st.text_advance_requested(&click, &skip),
            "after switching to the mouse, ENTER no longer advances"
        );
    }

    #[test]
    fn source_disable_freezes_counters() {
        let mut tl = InputTimeline::new();
        tl.set(0, InputFrame::new(std::iter::empty::<&str>()));
        tl.set(1, InputFrame::new(["KEY_Z"]));
        tl.set(2, InputFrame::new(["KEY_Z"]));
        let mut st = InputState::new();
        st.advance(0, &tl);
        let before = st.counter("KEY_Z");
        st.apply_input(Some(false), None, None);
        st.advance(1, &tl);
        assert_eq!(
            st.counter("KEY_Z"),
            before,
            "counters freeze while KEY is disabled"
        );
        st.apply_input(Some(true), None, None);
        st.advance(2, &tl);
        assert_eq!(
            st.counter("KEY_Z"),
            1,
            "re-enabling produces a press edge from the physical state"
        );
    }

    /// `reverse/evidence/input_loop_vectors.json` (real pad-counter producers `0x4517dc`
    /// increment / `0x4517f4` release / `0x4517c4` decrement, and the LET store into a bound
    /// counter slot): while held (state 2) a script write persists and the event producer adds
    /// one; a release sets −1 and the next idle step decrements to −2 (state 0); with the button
    /// up a negative write is kept and a positive write clears to 0. A generic event leaves
    /// the KEYLAST / MOUSELAST latches alone.
    #[test]
    fn counter_producers_and_writes_match_0474_vectors() {
        use crate::test_evidence::{get, int, ints, rows};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/input_loop_vectors.flat.tsv"
        ));
        let base = "let_then_event_increment";
        let mut c = Counter {
            value: 1,
            down: true,
        };
        c.write(ints(get(&evidence, &format!("{base}.after_let")))[0]);
        c.step(true);
        assert_eq!(
            c.value,
            ints(get(&evidence, &format!("{base}.after_producer")))[0]
        );
        assert_eq!(c.value, ints(get(&evidence, &format!("{base}.counter")))[0]);
        assert!(c.down, "state 2 = held");
        assert_eq!(
            get(&evidence, &format!("{base}.producer")).trim_matches('"'),
            "0x4517dc"
        );

        let mut c = Counter {
            value: 7,
            down: true,
        };
        c.step(false);
        assert_eq!(
            vec![c.value, c.value, if c.down { 2 } else { 0 }],
            ints(get(&evidence, "reset_then_decrement.after_reset")),
            "release: counter -1, state 0"
        );
        c.step(false);
        assert_eq!(
            vec![c.value, c.value, if c.down { 2 } else { 0 }],
            ints(get(&evidence, "reset_then_decrement.after_decrement")),
            "idle decrement: -2"
        );
        assert_eq!(
            get(&evidence, "reset_then_decrement.producers").trim(),
            "[\"0x4517f4\",\"0x4517c4\"]"
        );

        let mut c = Counter {
            value: 1,
            down: false,
        };
        c.write(int(get(&evidence, "state0_negative_write.rhs")));
        assert_eq!(
            c.value,
            int(get(&evidence, "state0_negative_write.read_back"))
        );
        let mut c = Counter {
            value: 1,
            down: false,
        };
        c.write(int(get(&evidence, "state0_positive_write_zeroes.rhs")));
        assert_eq!(
            c.value,
            int(get(&evidence, "state0_positive_write_zeroes.read_back"))
        );
        assert_eq!(
            int(get(&evidence, "generic_event_leaves_latches.keylast")),
            127
        );
        assert_eq!(
            int(get(&evidence, "generic_event_leaves_latches.mouselast")),
            127
        );
    }

    /// `let_command_vectors_game.json` against the SDK run: the LET stores (menu int slot,
    /// window / KEYLAST / MOUSELAST byte slots, `_TEXT` slots, the mouse-L counter states, the
    /// INP slot) are identical on the game build (LET handler `0x43ed98 -> 0x43fa74`, the
    /// globals through its own operand pairs).
    #[test]
    fn let_command_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/let_command_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/let_command_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/let_command_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "14");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(get(&diff, "twins.let"), get(&check, "handlers.39.game"));
    }

    /// `input_loop_vectors_game.json` against the SDK run: the pad-counter producers (hold +1,
    /// reset −1, idle −1), the latch check and the state-0 write rules are identical on the game
    /// build; the producers are entries of the input-update function `0x4517ae -> 0x452fe6`
    /// (`0x4517dc/0x4517f4/0x4517c4 -> 0x453014/0x45302c/0x452ffc`, paired instructions).
    #[test]
    fn input_loop_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/input_loop_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/input_loop_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/input_loop_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "5");
        assert_eq!(get(&diff, "twins.inc"), "\"0x453014\"");
        assert_eq!(get(&diff, "twins.reset"), "\"0x45302c\"");
        assert_eq!(get(&diff, "twins.dec"), "\"0x452ffc\"");
    }

    /// `reverse/evidence/let_command_vectors.json` (real `LET` store `0x41ff31`→variable write):
    /// a mouse-L counter write follows the held state — held (state 2) keeps 3 and zeroes a 0,
    /// released (state 0) turns a positive 3 into 0 — and a float RHS into the MENU int slot
    /// truncates toward zero (1.9 → 1). The `_TEXT` / `_TEXT_FLAG` string slots are writable
    /// (cleared here) and the window / KEYLAST / MOUSELAST byte slots store their write.
    #[test]
    fn let_command_vectors_match_0474_stores() {
        use crate::test_evidence::{get, int, rows};
        use crate::value::Value;
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/let_command_vectors.flat.tsv"
        ));
        for (case, state) in [
            ("mouse_l_state2_rhs3", true),
            ("mouse_l_state0_rhs3", false),
            ("mouse_l_state2_rhs0", true),
        ] {
            let base = case.to_string();
            let mut c = Counter {
                value: 1,
                down: state,
            };
            assert_eq!(
                i64::from(state) * 2,
                int(get(&evidence, &format!("{base}.state"))),
                "{case} held state"
            );
            c.write(int(get(&evidence, &format!("{base}.rhs"))));
            assert_eq!(
                c.value,
                int(get(&evidence, &format!("{base}.read_back"))),
                "{case}"
            );
        }
        assert_eq!(
            Value::Float(1.9).to_int_lossy(),
            int(get(&evidence, "menu_float_to_int.read_back"))
        );
        assert_eq!(int(get(&evidence, "menu_int.read_back")), 0x123);
        for slot in [
            "window_min",
            "window_close",
            "window_caption",
            "keylast",
            "mouselast",
        ] {
            assert_eq!(
                int(get(&evidence, &format!("{slot}.read_back"))),
                0,
                "{slot} stores 0 over 127"
            );
        }
        assert_eq!(get(&evidence, "text.read_back").trim_matches('"'), "");
        assert_eq!(int(get(&evidence, "text_flag.length")), 0);
        assert_eq!(int(get(&evidence, "inp_valid_index.read_back")), 2);
        assert_eq!(int(get(&evidence, "inp_zero_index_ignored.read_back")), 7);
    }

    #[test]
    fn script_write_is_clamped_by_physical_state() {
        let mut st = InputState::new();
        st.set_counter("MOUSE_L", 5);
        assert_eq!(
            st.counter("MOUSE_L"),
            0,
            "positive values clear to 0 when not held"
        );
        let mut tl = InputTimeline::new();
        tl.set(0, InputFrame::new(["MOUSE_L"]));
        st.advance(0, &tl);
        st.set_counter("MOUSE_L", 5);
        assert_eq!(
            st.counter("MOUSE_L"),
            5,
            "positive values persist while held"
        );
        st.set_counter("MOUSE_L", 0);
        assert_eq!(st.counter("MOUSE_L"), 0, "writing 0 while held clears");
    }

    #[test]
    fn wheel_pulse_is_one_frame() {
        let mut tl = InputTimeline::new();
        tl.set(
            0,
            InputFrame::new(std::iter::empty::<&str>()).with_pulse("MOUSE_U"),
        );
        tl.set(1, InputFrame::new(std::iter::empty::<&str>()));
        let mut st = InputState::new();
        st.advance(0, &tl);
        assert_eq!(st.counter("MOUSE_U"), 1, "pulse frame = 1");
        st.advance(1, &tl);
        assert_eq!(st.counter("MOUSE_U"), -1, "auto-release the next frame");
    }

    #[test]
    fn last_key_and_mouse_codes_follow_engine() {
        let mut tl = InputTimeline::new();
        tl.set(0, InputFrame::new(std::iter::empty::<&str>()));
        tl.set(1, InputFrame::new(["KEY_A"]));
        tl.set(2, InputFrame::new(std::iter::empty::<&str>()));
        tl.set(3, InputFrame::new(["MOUSE_L"]));
        let mut st = InputState::new();
        for frame in 0..=3 {
            st.advance(frame, &tl);
        }
        assert_eq!(st.keylast(), 65, "_KEYLAST = VK_A");
        assert_eq!(st.mouselast(), 1, "_MOUSELAST = left button code 1");
    }

    #[test]
    fn inp_write_uses_same_clamp_as_named_buttons() {
        let mut st = InputState::new();
        st.set_counter_code(0x5a, 7);
        assert_eq!(
            st.inp(0x5a).unwrap(),
            0,
            "positive write-backs clear to 0 when not held"
        );
        let mut tl = InputTimeline::new();
        tl.set(0, InputFrame::new(["KEY_Z"]));
        st.advance(0, &tl);
        st.set_counter_code(0x5a, 7);
        assert_eq!(
            st.inp(0x5a).unwrap(),
            7,
            "positive values persist while held"
        );
    }

    #[test]
    fn mouse_settings_are_script_visible() {
        let mut st = InputState::new();
        st.apply_mouse(
            Some(1),
            Some(1500),
            Some(1),
            Some(0),
            Some(0),
            Some(11),
            Some(50),
            Some(20),
            Some(8),
            Some(8),
            Some(b"ES.MCURSOR"),
        );
        let s = st.settings();
        assert_eq!(s.mouse_mode, 1);
        assert_eq!(s.mouse_time_ms, 1500);
        assert!(s.move_reactive && !s.click_reactive && !s.wheel_reactive);
        assert_eq!(s.cursor, 11);
        assert_eq!(s.cursor_hotspot, (8, 8));
        assert_eq!(st.cursor(), (50, 20));
        assert_eq!(s.cursor_id, b"ES.MCURSOR");
        assert_eq!(st.take_cursor_warp(), Some((Some(50), Some(20))));
    }

    #[test]
    fn mouse_keyword_vectors_drive_apply_mouse() {
        use crate::test_evidence::{get, int, ints, rows};
        let ev = rows(include_str!(
            "../../../../reverse/evidence/p2_mouse_vectors.flat.tsv"
        ));
        {
            let d = InputSettings::default();
            let row = |key: &str| get(&ev, &format!("initial_state.{key}"));
            assert_eq!(i64::from(d.mouse_mode), int(row("mode_596760")));
            assert_eq!(d.mouse_mode == 1, int(row("autohide_596764")) != 0);
            assert_eq!(d.mouse_time_ms as u32, int(row("time_596768")) as u32);
        }
        for label in ["cursor_hidden", "cursor_shown"] {
            let base = format!("keyword_groups.click_mode_time_wheel_{label}");
            let row = |key: &str| get(&ev, &format!("{base}.{key}"));
            assert_eq!(row("ret"), "0");
            assert_eq!(row("errors"), "[]");
            assert_eq!(row("counter_reads"), "[]");
            let mut st = InputState::new();
            st.settings_mut().mouse_mode = 1;
            st.apply_mouse(
                Some(1),
                Some(2500),
                Some(0),
                Some(0),
                Some(0),
                None,
                None,
                None,
                None,
                None,
                None,
            );
            let s = st.settings();
            assert_eq!(i64::from(s.mouse_mode), int(row("mode_596760")));
            assert_eq!(s.mouse_mode == 1, int(row("autohide_596764")) != 0);
            assert_eq!(s.mouse_time_ms as u32, int(row("time_596768")) as u32);
            assert_eq!(s.move_reactive, int(row("win_move_2b6")) != 0, "{base}");
            assert_eq!(s.click_reactive, int(row("win_click_2b7")) != 0, "{base}");
            assert_eq!(s.wheel_reactive, int(row("win_wheel_2b8")) != 0, "{base}");
        }
        for (index, id, expected) in [
            (0i64, 0x7f00i64, 0i64),
            (1, 0x7f01, 1),
            (2, 0x7f02, 2),
            (3, 0x7f03, 3),
            (4, 0x7f04, 4),
            (5, 0x7f82, 5),
            (6, 0x7f83, 6),
            (7, 0x7f84, 7),
            (8, 0x7f85, 8),
            (9, 0x7f86, 9),
            (10, 0x7f88, 10),
            (11, 0x7f89, 11),
            (12, 0x7f8a, 12),
            (13, 0x7f8b, 13),
            (14, 0x7f00, 0),
            (-1, 0x7f00, 0),
        ] {
            let base = format!("keyword_groups.cursor_{index}");
            let calls = get(&ev, &format!("{base}.calls"));
            let needle = "\"LoadCursorA\",0,";
            let rest = &calls[calls.find(needle).expect("LoadCursorA") + needle.len()..];
            let end = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            let loaded: i64 = rest[..end].parse().expect("cursor id");
            assert_eq!(loaded, id, "{base}");
            let mut st = InputState::new();
            st.apply_mouse(
                None,
                None,
                None,
                None,
                None,
                Some(index),
                None,
                None,
                None,
                None,
                None,
            );
            assert_eq!(st.settings().cursor, expected, "{base}");
        }
        for value in [0i64, 1, 2, 3, -1, 0x1_0000_0000] {
            for state in [
                "cursor_hidden",
                "cursor_shown",
                "shown_awake",
                "hidden_awake",
            ] {
                let base = format!("mode_time_flags.mode_{value}_{state}");
                let mut st = InputState::new();
                st.settings_mut().mouse_mode = 1;
                st.apply_mouse(
                    Some(value),
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                );
                assert_eq!(
                    i64::from(st.settings().mouse_mode),
                    int(get(&ev, &format!("{base}.mode_596760"))),
                    "{base}"
                );
                assert_eq!(
                    st.settings().mouse_mode == 1,
                    int(get(&ev, &format!("{base}.autohide_596764"))) != 0,
                    "{base}"
                );
            }
        }
        for value in [2500i64, 0, -1, -2000, 0x1_0000_0005] {
            let base = format!("mode_time_flags.time_{value}");
            let recorded = int(get(&ev, &format!("{base}.time_596768")));
            let mut st = InputState::new();
            st.apply_mouse(
                None,
                Some(value),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
            );
            assert_eq!(
                st.settings().mouse_time_ms as u32,
                recorded as u32,
                "{base}"
            );
            assert_eq!(
                st.settings().mouse_time_ms,
                i64::from(recorded as i32),
                "{base}"
            );
        }
        for (name, field) in [
            ("move", "win_move_2b6"),
            ("click", "win_click_2b7"),
            ("wheel", "win_wheel_2b8"),
        ] {
            for value in [1i64, 0, 256, -1, 0x100] {
                let base = format!("mode_time_flags.{name}_{value}");
                let byte = int(get(&ev, &format!("{base}.{field}")));
                assert_eq!(byte, i64::from(value as u8), "{base} stored byte");
                let (m, c, w) = match name {
                    "move" => (Some(value), None, None),
                    "click" => (None, Some(value), None),
                    _ => (None, None, Some(value)),
                };
                let mut st = InputState::new();
                st.apply_mouse(None, None, m, c, w, None, None, None, None, None, None);
                let s = st.settings();
                let flag = match name {
                    "move" => s.move_reactive,
                    "click" => s.click_reactive,
                    _ => s.wheel_reactive,
                };
                assert_eq!(flag, byte != 0, "{base}");
            }
        }
        {
            let base = "warp.x_y";
            let mut st = InputState::new();
            st.apply_mouse(
                None,
                None,
                None,
                None,
                None,
                None,
                Some(100),
                Some(200),
                None,
                None,
                None,
            );
            assert_eq!(
                st.cursor(),
                (
                    int(get(&ev, &format!("{base}.win_x_2ac"))),
                    int(get(&ev, &format!("{base}.win_y_2b0")))
                )
            );
            assert!(get(&ev, &format!("{base}.calls")).contains("[\"SetCursorPos\",110,400]"));
            assert_eq!(st.take_cursor_warp(), Some((Some(100), Some(200))));
            assert_eq!(st.take_cursor_warp(), None);
        }
        {
            let base = "warp.x_only_keeps_y";
            let mut st = InputState::new();
            st.set_cursor(7, 9);
            st.apply_mouse(
                None,
                None,
                None,
                None,
                None,
                None,
                Some(100),
                None,
                None,
                None,
                None,
            );
            assert_eq!(
                st.cursor(),
                (
                    int(get(&ev, &format!("{base}.win_x_2ac"))),
                    int(get(&ev, &format!("{base}.win_y_2b0")))
                )
            );
            assert_eq!(st.take_cursor_warp(), Some((Some(100), None)));
        }
        for (case, hx, hy) in [
            ("id_with_asset_hx_8_hy_8", 8i64, 8i64),
            ("id_with_asset_hx_0x12345_hy_neg1", 0x12345, -1),
        ] {
            let base = format!("custom_cursor.{case}");
            let icon = ints(get(&ev, &format!("{base}.iconinfo")));
            let mut st = InputState::new();
            st.apply_mouse(
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                Some(hx),
                Some(hy),
                Some(b"ES.MCURSOR"),
            );
            assert_eq!(icon[0], 0, "{base} fIcon");
            assert_eq!(st.settings().cursor_hotspot, (icon[1], icon[2]), "{base}");
            assert_eq!(st.settings().cursor_id, b"ES.MCURSOR", "{base}");
        }
        {
            let base = "keyword_groups.hx_hy_id_without_asset_list";
            let mut st = InputState::new();
            st.apply_mouse(
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                Some(8),
                Some(8),
                Some(b"ES.MCURSOR"),
            );
            assert_eq!(get(&ev, &format!("{base}.ret")), "0");
            assert_eq!(get(&ev, &format!("{base}.calls")), "[]");
            assert_eq!(st.settings().cursor_hotspot, (8, 8));
            assert_eq!(st.settings().cursor_id, b"ES.MCURSOR");
        }
    }

    #[test]
    fn mouse_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/p2_mouse_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/p2_mouse_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/p2_mouse_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "6");
        assert_eq!(get(&diff, "twins.mouse"), "\"0x4440a4\"");
        assert_eq!(get(&diff, "twins.frame_loop"), "\"0x41260a\"");
        assert_eq!(get(&diff, "twins.show_cursor"), "\"0x439310\"");
        assert_eq!(get(&diff, "twins.cursor_builder"), "\"0x4446d0\"");
    }
}
