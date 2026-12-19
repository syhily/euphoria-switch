mod draw;
mod layout;
mod state;

pub use state::RevealInput;
pub use state::TextState;

pub mod flag {

    pub const HALF: u8 = b'1';

    pub const FULL: u8 = b'2';

    pub const RETURN: u8 = b'R';

    pub const PAGE: u8 = b'P';

    pub const CLICK_RETURN: u8 = b'r';

    pub const CLICK_PAGE: u8 = b'p';

    pub const CLICK: u8 = b'C';

    pub const END: u8 = b'E';
}

pub const KINSOKU_LINE_END: [[u8; 2]; 3] = [[0x81, 0x75], [0x81, 0x77], [0x81, 0x69]];

pub const KINSOKU_LINE_START: [[u8; 2]; 23] = [
    [0x82, 0x9f],
    [0x82, 0xa1],
    [0x82, 0xa3],
    [0x82, 0xa5],
    [0x82, 0xa7],
    [0x82, 0xe1],
    [0x82, 0xe3],
    [0x82, 0xe5],
    [0x82, 0xc1],
    [0x83, 0x40],
    [0x83, 0x42],
    [0x83, 0x44],
    [0x83, 0x46],
    [0x83, 0x48],
    [0x83, 0x83],
    [0x83, 0x85],
    [0x83, 0x87],
    [0x83, 0x62],
    [0x81, 0x42],
    [0x81, 0x41],
    [0x81, 0x76],
    [0x81, 0x78],
    [0x81, 0x6a],
];

pub const KINSOKU_PAIR_HEAD: [u8; 2] = [0x81, 0x49];

pub const KINSOKU_PAIR_TAIL: [u8; 2] = [0x81, 0x48];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextCell {
    pub width: i16,

    pub height: i16,

    pub delay: i16,

    pub fg: u32,

    pub bg: u32,

    pub antialias: u8,

    pub gradation: u8,

    pub bold: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextFontState {
    pub sx: i32,
    pub sy: i32,
    pub color: u32,
    pub color2: u32,
    pub antialias: u8,
    pub gradation: u8,
    pub bold: u8,
    pub draw_mode: u8,
    pub bno: u8,
}

impl Default for TextFontState {
    fn default() -> Self {
        Self {
            sx: 0x14,
            sy: 0x14,
            color: 0x00ff_ffff,
            color2: 0x00ff_ffff,
            antialias: 1,
            gradation: 0,
            bold: 0,
            draw_mode: 0,
            bno: 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextGlyphStyle {
    pub fg: u32,
    pub bg: u32,
    pub antialias: bool,
    pub gradation: u8,
    pub bold: bool,
}

impl Default for TextGlyphStyle {
    fn default() -> Self {
        Self {
            fg: 0x00ff_ffff,
            bg: 0x00ff_ffff,
            antialias: true,
            gradation: 0,
            bold: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextGlyphDraw {
    pub codec: yu_format::Codec,

    pub bytes: smallvec::SmallVec<[u8; 2]>,

    pub full: bool,

    pub x: i64,
    pub y: i64,

    pub width: i16,
    pub height: i16,

    pub style: TextGlyphStyle,

    pub draw_mode: u8,

    pub bno: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextStep {
    Glyph(TextGlyphDraw),
    PageClear,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextFrame {
    pub layer_id: Vec<u8>,
    pub output_mode: u8,
    pub page_clear_seq: u64,
    pub cursor_x: i64,
    pub cursor_y: i64,
    pub click: bool,

    pub bytes: Vec<u8>,
    pub flags: Vec<u8>,

    pub font: TextFontState,
    pub first_step: usize,
    pub total_steps: usize,
    pub steps: Vec<TextStep>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextSnapshot {
    pub layer_id: Vec<u8>,
    pub bytes: Vec<u8>,
    pub flags: Vec<u8>,
    pub cells: Vec<TextCell>,
    pub font: TextFontState,

    pub codec: yu_format::Codec,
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

    pub skip_mode: bool,
    pub cursor_x: i64,
    pub cursor_y: i64,
    pub click_buttons: [i64; 4],
    pub skip_buttons: [i64; 4],
    pub window: Option<(i64, i64)>,
}

impl From<&TextState> for TextSnapshot {
    fn from(s: &TextState) -> Self {
        Self {
            layer_id: s.layer_id.clone(),
            bytes: s.bytes.clone(),
            flags: s.flags.clone(),
            cells: s.cells.clone(),
            font: s.font,
            codec: s.codec,
            output_mode: s.output_mode,
            wait_ms: s.wait_ms,
            autoreturn: s.autoreturn,
            autopage: s.autopage,
            autoclick: s.autoclick,
            click: s.click,
            clear_pending: s.clear_pending,
            clear_seq: s.clear_seq,
            page_clear_seq: s.page_clear_seq,
            reveal_flags: s.reveal_flags,
            reveal_bytes: s.reveal_bytes,
            skip_mode: s.skip_mode,
            cursor_x: s.cursor_x,
            cursor_y: s.cursor_y,
            click_buttons: s.click_buttons,
            skip_buttons: s.skip_buttons,
            window: s.window,
        }
    }
}
