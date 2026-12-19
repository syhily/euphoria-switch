mod json;

use std::borrow::Cow;
use std::fmt;

use crate::code;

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

    pub fn script(file: impl Into<String>, label: Option<String>, pc: u32, cmd: Option<String>) -> Self {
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diag(pub(crate) Box<DiagFields>);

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

impl Diag {
    pub fn new(code: &'static str, severity: Severity, boundary: Boundary) -> Self {
        Self(Box::new(DiagFields {
            code: Cow::Borrowed(code),
            severity,
            boundary,
            where_: Loc::None,
            detail: String::new(),
            causes: Vec::new(),
        }))
    }

    pub fn from_fields(fields: DiagFields) -> Self {
        Self(Box::new(fields))
    }

    pub fn fatal(code: &'static str, boundary: Boundary) -> Self {
        Self::new(code, Severity::Fatal, boundary)
    }

    pub fn recoverable(code: &'static str, boundary: Boundary) -> Self {
        Self::new(code, Severity::Recoverable, boundary)
    }

    pub fn unimplemented(code: &'static str, boundary: Boundary) -> Self {
        Self::new(code, Severity::Unimplemented, boundary)
    }

    pub fn info(code: &'static str, boundary: Boundary) -> Self {
        Self::new(code, Severity::Info, boundary)
    }

    #[must_use]
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    #[must_use]
    pub fn at(mut self, loc: Loc) -> Self {
        self.where_ = loc;
        self
    }

    #[must_use]
    pub fn at_data(self, path: impl Into<Vec<u8>>, offset: u64) -> Self {
        self.at(Loc::data(path, offset))
    }

    #[must_use]
    pub fn at_table(self, name: impl Into<String>) -> Self {
        self.at(Loc::table(name))
    }

    #[must_use]
    pub fn caused_by(mut self, cause: Diag) -> Self {
        self.causes.push(cause);
        self
    }

    pub fn is_missing(&self) -> bool {
        self.code == code::vfs::MISSING
    }
}

impl fmt::Display for Diag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}[{}] ", self.severity.as_str(), self.code.as_ref())?;
        match &self.where_ {
            Loc::Script { file, label, pc, cmd } => {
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
