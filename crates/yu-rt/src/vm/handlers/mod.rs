mod build_handler_table;
pub use build_handler_table::build_handler_table;
mod vm;

use yu_diag::Boundary;

use crate::event::{ArgValue, Domain, JumpKind, VmEvent};
use crate::expr::LValue;
use crate::task::{Effect, StepOutcome, TaskSeed};
use crate::value::{ElemType, Value, VarRef, VarSpace};
use crate::vm::{
    Cmd, CmdWindow, ExecState, GosubFrame, IfFrame, LoopFrame, VaractPlan, Vm, VmError,
};
use crate::{code, diag, scriptpos};

pub const NEST_LIMIT: usize = 64;

pub const GOSUB_MAX_CALLS: usize = 64;

pub fn required_commands(yscm: &crate::tables::YscmTable) -> Result<(), yu_diag::Diag> {
    const REQUIRED: &[&str] = &[
        "GOSUB", "RETURN", "GO", "IF", "ELSE", "IFBLEND", "IFEND", "LOOP", "LOOPEND", "WAIT",
        "LET", "INT", "FLT", "STR", "END",
    ];
    for name in REQUIRED {
        if yscm.index_of(name).is_none() {
            return Err(diag::fatal(
                code::table::INCOMPLETE,
                Boundary::Table,
                format!("ysc.ybn lacks the runtime-core required command `{name}` (incomplete project command table)"),
            )
            .at_table("ysc.ybn"));
        }
    }
    Ok(())
}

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

const DEFAULT_SLOT_COMMANDS_0495: &[&str] = &[
    "F_FLT",
    "F_INT",
    "F_STR",
    "F_VAR",
    "G_FLT",
    "G_FLT2",
    "G_FLT3",
    "G_FLT4",
    "G_INT",
    "G_INT2",
    "G_INT3",
    "G_INT4",
    "G_STR",
    "G_STR2",
    "G_STR3",
    "G_STR4",
    "G_VAR",
    "MACRO",
    "S_VAR",
    "_IFDEF",
    "_IFNDEF",
    "_IFEND",
    ");",
    "SYSTEMMODE",
    "COMPILEMODE",
    "RELEASEMODE",
    "PROJECTFOLDER",
];

const NOOP_COMMANDS_0495: &[&str] = &[
    "DEBUGLIST",
    "LABEL",
    "PREP",
    "RETURNBREAK",
    "S_INT",
    "S_FLT",
    "S_STR",
    "SAVEINFO",
    "VAR",
];

const DEFAULT_SLOT_COMMANDS_0555: &[&str] = &[
    "F_FLT",
    "F_INT",
    "F_STR",
    "F_VAR",
    "G_FLT",
    "G_FLT2",
    "G_FLT3",
    "G_FLT4",
    "G_INT",
    "G_INT2",
    "G_INT3",
    "G_INT4",
    "G_STR",
    "G_STR2",
    "G_STR3",
    "G_STR4",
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

const NOOP_COMMANDS_0555: &[&str] = &[
    "ALIAS",
    "DEBUGLIST",
    "PREP",
    "RETURNBREAK",
    "S_INT",
    "S_FLT",
    "S_STR",
];

const GUARD_NOOP_COMMANDS_0555: &[&str] = &["LABEL", "SAVEINFO", "VAR"];

const IMAGE_HEADER_PROBE: usize = 4096;

pub mod control;
mod file_io;
pub mod helpers;
pub mod media_info;
pub mod system;
mod text;
pub mod variables;

use helpers::{compose_window_arg, domain_of};

pub(crate) use helpers::build_varact_plan;
