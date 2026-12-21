pub mod args;
mod build_handler_table;
pub mod char_ops;
mod dispatch;
pub(crate) mod windows;

pub use build_handler_table::build_handler_table;
use yu_model::event::Domain;

pub const NEST_LIMIT: usize = 64;

pub const GOSUB_MAX_CALLS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandlerKind {
    Gosub,
    Return,
    Go,
    If,
    Else,
    Ifblend,
    Ifend,
    Ifbreak,
    Ifcontinue,
    Loop,
    Loopend,
    Loopbreak,
    Loopcontinue,
    Wait,
    Fps,
    End,
    Let,
    Declare,
    Varinfo,
    Varact,
    Math,
    Task,
    Taskend,
    Taskinfo,
    Systeminfo,

    Fileinfo,

    Math3d,

    Cginfo,
    Fontinfo,
    Windowinfo,
    Menuinfo,

    Movie,

    Movieend,

    Movieinfo,

    Ymvinfo,

    Ymv,
    Text,
    TextOut,
    Word,
    ReturnCode,
    Labelinfo,

    Textinfo,

    Dialog,

    Clipact,

    Clipinfo,

    ErrorTable,

    Reginfo,

    NoopEval,

    Csv,

    Csvinfo,

    Domain(Domain),

    Noop,

    ScriptError,

    Unknown,
}

pub(crate) const DEFAULT_SLOT_COMMANDS: &[&str] = &[
    "G_FLT",
    "G_INT",
    "G_STR",
    "G_VAR",
    "MACRO",
    "S_VAR",
    "_IFDEF",
    "_IFNDEF",
    "_IFEND",
    "SYSTEMMODE",
    "COMPILEMODE",
    "RELEASEMODE",
    "PROJECTFOLDER",
];

pub(crate) const NOOP_COMMANDS: &[&str] = &["DEBUGLIST", "LABEL", "PREP", "RETURNBREAK", "S_FLT", "S_INT", "S_STR"];

pub(crate) const CHECK_NOOP_COMMANDS: &[&str] = &[
    "CDDA",
    "ERRORINFO",
    "MIDI",
    "MIDIEND",
    "MIDIINFO",
    "PLUG",
    "SAVEINFO",
    "VAR",
];

const IMAGE_HEADER_PROBE: usize = 4096;

pub mod control;
pub mod file_io;
pub mod media_info;
pub mod system;
mod text;
pub mod variables;

pub(crate) use variables::varinfo::build_varact_plan;

pub(crate) fn cp932_lossy(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    let mut s = String::with_capacity(bytes.len());
    for &b in bytes {
        if (0x20..0x7f).contains(&b) {
            s.push(b as char);
        } else {
            let _ = write!(s, "\\x{b:02x}");
        }
    }
    s
}
