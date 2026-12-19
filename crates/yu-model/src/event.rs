mod graphics_host;
mod movie;
mod vm_event;

use std::fmt;
use std::sync::Arc;

pub use graphics_host::GraphicsHost;
pub use movie::MovieAudioInfo;
pub use movie::MovieBackend;
pub use movie::MovieFrame;
pub use movie::MovieGeometry;
pub use movie::MovieHost;
pub use movie::MovieHostFactory;
pub use movie::MovieInfo;
pub use movie::NumberedCg;
pub use vm_event::VmEvent;
use yu_diag::Diag;

use crate::value::ElemType;
use crate::value::Value;
use crate::value::VarRef;

#[derive(Clone, Debug, PartialEq)]
pub struct ArgValue {
    pub slot: u8,
    pub value: Value,
    pub reference: Option<VarRef>,

    pub offset: bool,

    pub compound: u8,
}

impl ArgValue {
    pub fn new(slot: u8, value: Value) -> Self {
        Self {
            slot,
            value,
            reference: None,
            offset: false,
            compound: 0,
        }
    }

    pub fn with_ref(slot: u8, value: Value, var: VarRef) -> Self {
        Self {
            slot,
            value,
            reference: Some(var),
            offset: false,
            compound: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DomainArg<'a> {
    pub name: std::borrow::Cow<'a, str>,

    pub slot: u8,

    pub value: &'a Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JumpKind {
    Go,
    Gosub,
    Return,
    IfFalse,
    Else,
    LoopBack,
    LoopBreak,
    LoopContinue,
    IfBreak,
    IfContinue,
    TaskStart,
}

impl JumpKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            JumpKind::Go => "go",
            JumpKind::Gosub => "gosub",
            JumpKind::Return => "return",
            JumpKind::IfFalse => "if_false",
            JumpKind::Else => "else",
            JumpKind::LoopBack => "loop_back",
            JumpKind::LoopBreak => "loop_break",
            JumpKind::LoopContinue => "loop_continue",
            JumpKind::IfBreak => "if_break",
            JumpKind::IfContinue => "if_continue",
            JumpKind::TaskStart => "task_start",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Domain {
    Graphics,
    Sound,
    Input,
    File,
    Save,
    Menu,
    Window,
    Movie,
    Flash,
    Emote,
    System,
    Other,
}

impl Domain {
    pub const fn as_str(self) -> &'static str {
        match self {
            Domain::Graphics => "graphics",
            Domain::Sound => "sound",
            Domain::Input => "input",
            Domain::File => "file",
            Domain::Save => "save",
            Domain::Menu => "menu",
            Domain::Window => "window",
            Domain::Movie => "movie",
            Domain::Flash => "flash",
            Domain::Emote => "emote",
            Domain::System => "system",
            Domain::Other => "other",
        }
    }
}

pub trait SoundHost {
    fn apply_event(&mut self, ev: &VmEvent);

    fn advance(&mut self, _now_ms: u32) {}

    fn query(&mut self, command: &str, args: &[ArgValue]) -> Result<Value, Diag>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct VarSnapshot {
    pub ty: ElemType,

    pub dims: Vec<u32>,

    pub data: Vec<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LoadedVar {
    pub var: Option<VarRef>,
    pub snap: VarSnapshot,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct LoadedBlock {
    pub vars: Vec<LoadedVar>,
}

pub trait RegistryHost {
    fn read_value(&mut self, hive: &str, subkey: &[u8], name: Option<&[u8]>) -> Option<RegistryValue>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegistryValue {
    String(Vec<u8>),

    Dword(u32),
}

pub trait SaveHost {
    fn apply_event(&mut self, ev: &VmEvent);

    fn reserve(&mut self, dno: u32, var: VarRef, snap: &VarSnapshot) -> Result<(), Diag>;

    fn reserve_group(&mut self, dno: u32, ty: ElemType, group: u8, vars: &[(u16, VarSnapshot)]) -> Result<(), Diag>;

    fn flush(&mut self, file: &str) -> Result<(), Diag>;

    fn dno_limit(&self) -> u32 {
        1024
    }

    fn save_end(&mut self);

    fn load_block(&mut self, file: &str, dno: u32) -> Result<LoadedBlock, Diag>;

    fn load_mem_pack(&mut self, file: &str) -> Result<(), Diag> {
        let _ = file;
        Err(crate::diag::cmd_unimplemented(
            "LOAD",
            "the host does not implement the LOAD[FILE DNO=1024] memory pack slot",
        ))
    }

    fn save_mem(&mut self, slot: u32) -> Result<(), Diag> {
        let _ = slot;
        Err(crate::diag::cmd_unimplemented(
            "SAVE",
            "the host does not implement the SAVE[MEM] memory save slot",
        ))
    }

    fn pack_mem(&mut self) -> Result<(), Diag> {
        Err(crate::diag::cmd_unimplemented(
            "SAVE",
            "the host does not implement SAVE[MEM=99999] memory slot packing",
        ))
    }

    fn load_block_mem(&mut self, slot: u32, dno: u32) -> Result<LoadedBlock, Diag> {
        let _ = (slot, dno);
        Err(crate::diag::cmd_unimplemented(
            "LOAD",
            "the host does not implement the LOAD[MEM] memory save slot",
        ))
    }

    fn load_image_mem(&mut self, slot: u32, dno: u32) -> Result<CapturedImage, Diag> {
        let _ = (slot, dno);
        Err(crate::diag::cmd_unimplemented(
            "LOAD",
            "the host does not implement the LOAD[MEM][ID] image block",
        ))
    }

    fn reserve_image(&mut self, dno: u32, image: &CapturedImage) -> Result<(), Diag> {
        let _ = (dno, image);
        Err(crate::diag::cmd_unimplemented(
            "SAVE",
            "the host does not implement the SAVE[ID] image block",
        ))
    }

    fn load_image(&mut self, file: &str, dno: u32) -> Result<CapturedImage, Diag> {
        let _ = (file, dno);
        Err(crate::diag::cmd_unimplemented(
            "LOAD",
            "the host does not implement the LOAD[ID] image block",
        ))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapturedImage {
    pub width: u32,
    pub height: u32,

    pub rgba: Vec<u8>,
}

impl CapturedImage {
    pub fn len_bytes(&self) -> usize {
        self.width as usize * self.height as usize * 4
    }
}
