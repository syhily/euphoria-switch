mod input_binding;
pub use input_binding::InputBinding;
mod button_code_abi;
use button_code_abi::BUTTON_CODE_ABI;
mod input_state;
pub use input_state::InputState;

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use rustc_hash::FxHashMap;

pub type ButtonName = String;

fn is_mouse_button(rest: &str) -> bool {
    let base = rest.trim_start_matches("NUM_");
    let mut chars = base.chars();
    matches!(
        chars.next(),
        Some('L') | Some('R') | Some('M') | Some('U') | Some('D')
    ) && chars.all(|c| c.is_ascii_digit())
}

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
    pub fn step(&mut self, down: bool) {
        self.value = match (self.down, down) {
            (false, false) => self.value.wrapping_sub(1),
            (false, true) => 1,
            (true, false) => -1,
            (true, true) => self.value.wrapping_add(1),
        };
        self.down = down;
    }

    pub fn write(&mut self, value: i64) {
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
