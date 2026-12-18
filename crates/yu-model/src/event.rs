mod vm_event;
pub use vm_event::VmEvent;
mod graphics_host;
pub use graphics_host::GraphicsHost;

use std::fmt;
use std::sync::Arc;

use crate::value::{ElemType, Value, VarRef};
use yu_diag::Diag;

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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MovieInfo {
    pub frames: u32,

    pub width: u32,

    pub height: u32,

    pub fps: u32,

    pub has_alpha: bool,
}

pub struct NumberedCg<'a> {
    pub prefix: &'a [u8],
    pub names: &'a [Vec<u8>],
    pub suffix: &'a [u8],
    pub slot: u8,
    pub frame: u64,
    pub script: u32,
    pub pc: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MovieGeometry {
    pub x: f64,

    pub y: f64,

    pub sx: f64,

    pub sy: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct MovieFrame<'a> {
    pub width: u32,
    pub height: u32,
    pub rgba: &'a [u8],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MovieAudioInfo {
    pub sample_rate: u32,

    pub channels: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MovieBackend {
    #[default]
    Auto,
    Builtin,
    External,
}

impl MovieBackend {
    pub fn parse(text: &str) -> Result<Self, String> {
        match text.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "builtin" => Ok(Self::Builtin),
            "external" => Ok(Self::External),
            other => Err(format!(
                "movie_backend accepts only auto|builtin|external, got `{other}`"
            )),
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Builtin => "builtin",
            Self::External => "external",
        }
    }
}

#[derive(Clone)]
pub struct MovieHostFactory(Arc<dyn Fn() -> Box<dyn MovieHost>>);

impl MovieHostFactory {
    #[must_use]
    pub fn new(create: impl Fn() -> Box<dyn MovieHost> + 'static) -> Self {
        Self(Arc::new(create))
    }

    #[must_use]
    pub fn create(&self) -> Box<dyn MovieHost> {
        (self.0)()
    }
}

impl fmt::Debug for MovieHostFactory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MovieHostFactory")
    }
}

pub trait MovieHost {
    fn open(&mut self, file: &[u8], bytes: &[u8]) -> Result<(), Diag>;

    fn set_playing(&mut self, playing: bool) -> Result<(), Diag>;

    fn set_volume(&mut self, volume: i64);

    fn set_geometry(&mut self, geometry: MovieGeometry);

    fn is_playing(&mut self) -> bool {
        true
    }

    fn media_size(&mut self) -> Option<(u32, u32)> {
        None
    }

    fn frame(&mut self, _now_ms: u64) -> Option<MovieFrame<'_>> {
        None
    }

    fn take_frame(&mut self, now_ms: u64) -> Option<(u32, u32, Vec<u8>)> {
        let frame = self.frame(now_ms)?;
        Some((frame.width, frame.height, frame.rgba.to_vec()))
    }

    fn recycle_frame_buffer(&mut self, _rgba: Vec<u8>) {}

    fn audio_written_pts(&self) -> Option<f64> {
        None
    }

    fn set_av_clock(&mut self, _clock_ms: Option<u64>) {}

    fn take_audio(&mut self, _out: &mut Vec<i16>) -> Option<MovieAudioInfo> {
        None
    }

    fn take_audio_limited(
        &mut self,
        out: &mut Vec<i16>,
        _max_frames: usize,
    ) -> Option<MovieAudioInfo> {
        self.take_audio(out)
    }

    fn backend_label(&self) -> &'static str {
        "custom"
    }

    fn close(&mut self);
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
    fn read_value(
        &mut self,
        hive: &str,
        subkey: &[u8],
        name: Option<&[u8]>,
    ) -> Option<RegistryValue>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegistryValue {
    String(Vec<u8>),

    Dword(u32),
}

pub trait SaveHost {
    fn apply_event(&mut self, ev: &VmEvent);

    fn reserve(&mut self, dno: u32, var: VarRef, snap: &VarSnapshot) -> Result<(), Diag>;

    fn reserve_group(
        &mut self,
        dno: u32,
        ty: ElemType,
        group: u8,
        vars: &[(u16, VarSnapshot)],
    ) -> Result<(), Diag>;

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
