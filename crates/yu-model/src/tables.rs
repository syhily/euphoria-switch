mod label;
mod script_file;
mod var;
mod yscm;

pub use label::Label;
pub use label::LabelTable;
pub use script_file::ScriptFile;
pub use var::VarImage;
pub use var::VarInit;
pub use var::VarRecord;
pub use var::decode_str_init;
pub use yscm::CommandDecl;
pub use yscm::ParamDecl;
pub use yscm::ParamKind;
pub use yscm::RANGE_MAX;
pub use yscm::RANGE_MIN;
pub use yscm::RangeViolation;
pub use yscm::YscmTable;
pub use yscm::keyword_range_check;
use yu_diag::Boundary;

use crate::code;
use crate::diag;

pub const DEFAULT_SCRIPT_KEY: [u8; 4] = yu_format::key::DEFAULT_KEY_BYTES;

pub fn wrap_table(what: &str, cause: yu_diag::Diag) -> yu_diag::Diag {
    let code = if cause.code == yu_format::code::MAGIC {
        code::table::BAD_MAGIC
    } else {
        code::table::INCOMPLETE
    };
    diag::fatal(code, Boundary::Table, format!("{what}: {}", cause.detail))
        .at_table(what)
        .caused_by(cause)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptEntry {
    pub index: u32,

    pub path: Vec<u8>,

    pub file_time: u64,

    pub var_count: u32,

    pub label_count: u32,

    pub text_count: u32,
}

#[derive(Clone, Debug)]
pub struct ScriptList {
    pub version: u32,
    pub entries: Vec<ScriptEntry>,
}

impl ScriptList {
    pub fn from_format(fmt: yu_format::script::ystl::ScriptList) -> Result<Self, yu_diag::Diag> {
        let entries = fmt
            .entries
            .iter()
            .map(|e| ScriptEntry {
                index: e.index,
                path: e.name.clone(),
                file_time: e.file_time,
                var_count: e.var_count,
                label_count: e.label_count,
                text_count: e.text_count,
            })
            .collect();
        Ok(Self {
            version: fmt.version,
            entries,
        })
    }

    pub fn text_count(&self, script_id: u16) -> Option<u32> {
        self.entries.get(script_id as usize).map(|e| e.text_count)
    }

    pub fn path_of(&self, script_id: u16) -> Option<&[u8]> {
        self.entries.get(script_id as usize).map(|e| e.path.as_slice())
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupRec {
    pub opcode: u8,
    pub window_count: u8,
    pub param: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowRec {
    pub kind: u8,
    pub flag: u8,
    pub slot: u16,
    pub length: u32,
    pub offset: u32,
}

impl WindowRec {
    pub fn from_bytes(b: &[u8]) -> Self {
        Self {
            kind: b[0],
            flag: b[1],
            slot: u16::from_le_bytes([b[2], b[3]]),
            length: u32::from_le_bytes([b[4], b[5], b[6], b[7]]),
            offset: u32::from_le_bytes([b[8], b[9], b[10], b[11]]),
        }
    }
}

#[derive(Clone, Debug)]
pub struct BootTables {
    pub yscm: YscmTable,
    pub labels: LabelTable,
    pub vars: VarImage,
    pub scripts: ScriptList,

    pub config: yu_format::script::yscf::Yscf,

    pub sysvars: crate::sysvar_abi::SysVarTable,
}

pub fn required_commands(yscm: &crate::tables::YscmTable) -> Result<(), yu_diag::Diag> {
    const REQUIRED: &[&str] = &[
        "GOSUB", "RETURN", "GO", "IF", "ELSE", "IFBLEND", "IFEND", "LOOP", "LOOPEND", "WAIT", "LET", "INT", "FLT",
        "STR", "END",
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
