mod decode;
mod encode;
mod reader;

pub use reader::push_u32;

pub const MAGIC: [u8; 8] = [0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08];

pub const MAX_SCRIPT_NAME: usize = 0x106;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IfEntry {
    pub loop_depth: u8,

    pub entry_pc: u32,

    pub end_pc: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GosubEntry {
    pub if_depth: u8,

    pub loop_depth: u8,

    pub return_pc: u32,

    pub return_script: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LoopEntry {
    pub if_depth: u8,

    pub body_pc: u32,

    pub end_pc: u32,

    pub counter: i64,

    pub limit: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptPosWire {
    pub gosub_count: GosubCount,

    pub tail_byte: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GosubCount {
    U8,

    U16,
}

pub const WIRE_GOSUB_U16: ScriptPosWire = ScriptPosWire {
    gosub_count: GosubCount::U16,
    tail_byte: true,
};

pub const WIRE_GOSUB_U8: ScriptPosWire = ScriptPosWire {
    gosub_count: GosubCount::U8,
    tail_byte: false,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScriptPos {
    pub if_entries: Vec<IfEntry>,
    pub gosub_entries: Vec<GosubEntry>,
    pub loop_entries: Vec<LoopEntry>,

    pub text_line: u32,

    pub pc: u32,

    pub script_name: Vec<u8>,

    pub tail_byte: u8,
}
