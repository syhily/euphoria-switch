#![allow(clippy::result_large_err)]
mod diag;
pub use diag::Diag;

pub mod code;
pub mod console;
pub mod facade;
pub mod json;
pub mod level;
pub mod sink;

pub use level::LogLevel;

pub use sink::{JsonlSink, LogSink, MemorySink, NullSink};

use std::borrow::Cow;
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Fatal,
    Recoverable,
    Unimplemented,
    Info,
    Verbose,
}

impl Severity {
    pub const fn as_str(self) -> &'static str {
        match self {
            Severity::Fatal => "Fatal",
            Severity::Recoverable => "Recoverable",
            Severity::Unimplemented => "Unimplemented",
            Severity::Info => "Info",
            Severity::Verbose => "Verbose",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::parse_str(s)
    }

    pub fn parse_str(s: &str) -> Option<Self> {
        match s {
            "Fatal" => Some(Severity::Fatal),
            "Recoverable" => Some(Severity::Recoverable),
            "Unimplemented" => Some(Severity::Unimplemented),
            "Info" => Some(Severity::Info),
            "Verbose" => Some(Severity::Verbose),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Boundary {
    Data,
    Format,
    Table,
    Script,
    Domain,
    Platform,
}

impl Boundary {
    pub const fn as_str(self) -> &'static str {
        match self {
            Boundary::Data => "Data",
            Boundary::Format => "Format",
            Boundary::Table => "Table",
            Boundary::Script => "Script",
            Boundary::Domain => "Domain",
            Boundary::Platform => "Platform",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "Data" => Some(Boundary::Data),
            "Format" => Some(Boundary::Format),
            "Table" => Some(Boundary::Table),
            "Script" => Some(Boundary::Script),
            "Domain" => Some(Boundary::Domain),
            "Platform" => Some(Boundary::Platform),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Loc {
    Script {
        file: String,
        label: Option<String>,
        pc: u32,
        cmd: Option<String>,
    },
    Data {
        path: Vec<u8>,
        offset: u64,
    },
    Table {
        name: String,
    },
    None,
}

impl Loc {
    pub fn data(path: impl Into<Vec<u8>>, offset: u64) -> Self {
        Loc::Data {
            path: path.into(),
            offset,
        }
    }

    pub fn table(name: impl Into<String>) -> Self {
        Loc::Table { name: name.into() }
    }

    pub fn script(
        file: impl Into<String>,
        label: Option<String>,
        pc: u32,
        cmd: Option<String>,
    ) -> Self {
        Loc::Script {
            file: file.into(),
            label,
            pc,
            cmd,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagFields {
    pub code: Cow<'static, str>,
    pub severity: Severity,
    pub boundary: Boundary,
    pub where_: Loc,
    pub detail: String,
    pub causes: Vec<Diag>,
}

impl std::ops::Deref for Diag {
    type Target = DiagFields;
    fn deref(&self) -> &DiagFields {
        &self.0
    }
}

impl std::ops::DerefMut for Diag {
    fn deref_mut(&mut self) -> &mut DiagFields {
        &mut self.0
    }
}

fn required<'a>(obj: &'a [(String, json::Json)], key: &str) -> Result<&'a json::Json, String> {
    json::get(obj, key).ok_or_else(|| format!("missing field `{key}`"))
}

fn parse_loc(value: &json::Json) -> Result<Loc, String> {
    let obj = json::as_obj(value)?;
    let kind = json::as_str(required(obj, "kind")?)?;
    match kind {
        "script" => {
            let file = json::as_str(required(obj, "file")?)?.to_string();
            let label = match required(obj, "label")? {
                json::Json::Null => None,
                other => Some(json::as_str(other)?.to_string()),
            };
            let pc = json::as_i64(required(obj, "pc")?)?;
            let pc = u32::try_from(pc).map_err(|_| format!("pc out of range: {pc}"))?;
            let cmd = match required(obj, "cmd")? {
                json::Json::Null => None,
                other => Some(json::as_str(other)?.to_string()),
            };
            Ok(Loc::script(file, label, pc, cmd))
        }
        "data" => {
            let path = json::bytes_from_string(json::as_str(required(obj, "path")?)?)?;
            let offset = json::as_i64(required(obj, "offset")?)?;
            let offset =
                u64::try_from(offset).map_err(|_| format!("offset out of range: {offset}"))?;
            Ok(Loc::data(path, offset))
        }
        "table" => Ok(Loc::table(
            json::as_str(required(obj, "name")?)?.to_string(),
        )),
        "none" => Ok(Loc::None),
        other => Err(format!("unknown location kind `{other}`")),
    }
}

impl fmt::Display for Diag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}[{}] ", self.severity.as_str(), self.code.as_ref())?;
        match &self.where_ {
            Loc::Script {
                file,
                label,
                pc,
                cmd,
            } => {
                write!(f, "Script({file}")?;
                if let Some(label) = label {
                    write!(f, "#{label}")?;
                }
                write!(f, "@pc={pc}")?;
                if let Some(cmd) = cmd {
                    write!(f, " cmd={cmd}")?;
                }
                write!(f, ")")?;
            }
            Loc::Data { path, offset } => {
                write!(f, "Data({:?}@{offset:#x})", String::from_utf8_lossy(path))?;
            }
            Loc::Table { name } => write!(f, "Table({name})")?,
            Loc::None => write!(f, "None")?,
        }
        if !self.detail.is_empty() {
            write!(f, ": {}", self.detail)?;
        }
        for cause in &self.causes {
            write!(f, "\n  caused by: {cause}")?;
        }
        Ok(())
    }
}
