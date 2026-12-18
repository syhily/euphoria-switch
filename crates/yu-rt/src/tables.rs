mod script_file;
pub use script_file::ScriptFile;
mod table_set;
pub use table_set::TableSet;

use std::collections::BTreeMap;

use yu_diag::Boundary;

use crate::value::ElemType;
use crate::{code, diag};

pub const DEFAULT_SCRIPT_KEY: [u8; 4] = yu_format::key::DEFAULT_KEY_BYTES;

fn wrap_table(what: &str, cause: yu_diag::Diag) -> yu_diag::Diag {
    let code = if cause.code == yu_format::code::MAGIC {
        code::table::BAD_MAGIC
    } else {
        code::table::INCOMPLETE
    };
    diag::fatal(code, Boundary::Table, format!("{what}: {}", cause.detail))
        .at_table(what)
        .caused_by(cause)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamKind {
    Numeric,

    String,

    VariableRef,

    NumericOffset,

    Other(u8),
}

impl ParamKind {
    pub const fn from_code(b: u8) -> Self {
        match b {
            0 => ParamKind::Numeric,
            1 => ParamKind::String,
            2 => ParamKind::NumericOffset,
            4 | 5 | 6 | 8 => ParamKind::VariableRef,
            other => ParamKind::Other(other),
        }
    }

    pub const fn is_string(self) -> bool {
        matches!(self, ParamKind::String)
    }

    pub const fn is_var_ref(self) -> bool {
        matches!(self, ParamKind::VariableRef)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParamDecl {
    pub name: String,

    pub kind: ParamKind,

    pub checker: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandDecl {
    pub name: String,
    pub params: Vec<ParamDecl>,
}

#[derive(Clone, Debug)]
pub struct YscmTable {
    pub version: u32,
    pub commands: Vec<CommandDecl>,
    by_name: BTreeMap<String, usize>,

    pub format: yu_format::yscm::CommandTable,
}

impl YscmTable {
    pub fn from_format(fmt: yu_format::yscm::CommandTable) -> Result<Self, yu_diag::Diag> {
        let mut by_name = BTreeMap::new();
        let mut commands = Vec::with_capacity(fmt.commands.len());
        for (i, c) in fmt.commands.iter().enumerate() {
            if by_name.insert(c.name.to_string(), i).is_some() {
                return Err(diag::fatal(
                    code::table::INCOMPLETE,
                    Boundary::Table,
                    format!("ysc.ybn: duplicate command name `{}`", c.name),
                )
                .at_table("ysc.ybn"));
            }
            commands.push(CommandDecl {
                name: c.name.to_string(),
                params: c
                    .args
                    .iter()
                    .map(|a| ParamDecl {
                        name: a.name.to_string(),
                        kind: ParamKind::from_code(a.flag),
                        checker: a.kind,
                    })
                    .collect(),
            });
        }
        Ok(Self {
            version: fmt.version,
            commands,
            by_name,
            format: fmt,
        })
    }

    pub fn command(&self, index: u8) -> Option<&CommandDecl> {
        self.commands.get(index as usize)
    }

    pub fn index_of(&self, name: &str) -> Option<usize> {
        self.by_name.get(name).copied()
    }

    pub fn len(&self) -> usize {
        self.commands.len()
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    pub fn param(&self, index: u8, slot: u8) -> Option<&ParamDecl> {
        self.command(index)?.params.get(slot as usize)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    pub name_bytes: Vec<u8>,

    pub name: String,

    pub hash: u32,

    pub pc: u32,

    pub script_id: u16,

    pub base_a: u8,

    pub base_b: u8,
}

#[derive(Clone, Debug)]
pub struct LabelTable {
    pub version: u32,
    pub labels: Vec<Label>,
    by_name: BTreeMap<Vec<u8>, usize>,
}

impl LabelTable {
    pub fn from_format(fmt: yu_format::yslb::YslLabels) -> Result<Self, yu_diag::Diag> {
        let mut by_name = BTreeMap::new();
        let mut labels = Vec::with_capacity(fmt.entries.len());
        for (i, e) in fmt.entries.iter().enumerate() {
            if by_name.insert(e.name.clone(), i).is_some() {
                return Err(diag::fatal(
                    code::table::INCOMPLETE,
                    Boundary::Table,
                    format!(
                        "ysl.ybn: duplicate label name `{}`",
                        String::from_utf8_lossy(&e.name)
                    ),
                )
                .at_table("ysl.ybn"));
            }
            labels.push(Label {
                name_bytes: e.name.clone(),
                name: String::from_utf8_lossy(&e.name).into_owned(),
                hash: e.field_a,
                pc: e.field_b,
                script_id: e.script_no,
                base_a: e.field_d,
                base_b: e.field_e,
            });
        }
        Ok(Self {
            version: fmt.version,
            labels,
            by_name,
        })
    }

    pub fn get_bytes(&self, name: &[u8]) -> Option<&Label> {
        self.by_name.get(name).map(|&i| &self.labels[i])
    }

    pub fn get(&self, name: &str) -> Option<&Label> {
        self.by_name.get(name.as_bytes()).map(|&i| &self.labels[i])
    }

    pub fn len(&self) -> usize {
        self.labels.len()
    }

    pub fn is_empty(&self) -> bool {
        self.labels.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Label> {
        self.labels.iter()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum VarInit {
    Int(i64),
    Float(f64),
    Str(Vec<u8>),

    None,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VarRecord {
    pub kind: u8,

    pub group: u8,

    pub script_id: u16,

    pub var_id: u16,

    pub value_type: u8,
    pub dims: Vec<u32>,
    pub init: VarInit,
}

#[derive(Clone, Debug)]
pub struct VarImage {
    pub version: u32,
    pub records: Vec<VarRecord>,
}

impl VarImage {
    pub fn from_format(fmt: yu_format::ysvr::VarDecls) -> Result<Self, yu_diag::Diag> {
        use yu_format::Init;
        let records = fmt
            .decls
            .iter()
            .map(|d| VarRecord {
                kind: d.kind,
                group: d.flag,
                script_id: d.file_id,
                var_id: d.slot,
                value_type: d.ty,
                dims: d.dims.clone(),
                init: match &d.init {
                    Init::None => VarInit::None,
                    Init::Int(v) => VarInit::Int(*v),
                    Init::Float(v) => VarInit::Float(*v),
                    Init::Str(s) => VarInit::Str(s.clone()),
                },
            })
            .collect();
        Ok(Self {
            version: fmt.version,
            records,
        })
    }

    pub fn globals(&self) -> impl Iterator<Item = &VarRecord> {
        self.records.iter().filter(|r| matches!(r.kind, 1 | 3))
    }

    pub fn locals_of(&self, script_id: u16) -> impl Iterator<Item = &VarRecord> {
        self.records
            .iter()
            .filter(move |r| r.kind == 2 && r.script_id == script_id)
    }
}

impl VarRecord {
    pub fn elem_type(&self) -> Option<ElemType> {
        ElemType::from_code(self.value_type)
    }

    pub fn init_value(&self) -> Option<crate::value::Value> {
        match &self.init {
            VarInit::Int(v) => Some(crate::value::Value::Int(*v)),
            VarInit::Float(v) => Some(crate::value::Value::Float(*v)),
            VarInit::Str(v) => Some(crate::value::Value::Str(decode_str_init(v))),
            VarInit::None => None,
        }
    }

    pub fn str_init_needs_eval(&self) -> bool {
        let VarInit::Str(raw) = &self.init else {
            return false;
        };
        if raw.is_empty() {
            return false;
        }
        match crate::expr::decode(raw) {
            Ok(ins) => !(ins.len() == 1 && ins[0].op == 0x4d),
            Err(_) => false,
        }
    }

    pub fn str_init_bytes(&self) -> Option<&[u8]> {
        match &self.init {
            VarInit::Str(raw) => Some(raw),
            _ => None,
        }
    }
}

pub fn decode_str_init(raw: &[u8]) -> Vec<u8> {
    let Ok(instrs) = crate::expr::decode(raw) else {
        return raw.to_vec();
    };
    let [ins] = instrs.as_slice() else {
        return raw.to_vec();
    };
    if ins.op != 0x4d {
        return raw.to_vec();
    }
    crate::expr::decode_string_literal(&ins.payload).unwrap_or_else(|_| raw.to_vec())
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
    pub fn from_format(fmt: yu_format::ystl::ScriptList) -> Result<Self, yu_diag::Diag> {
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
        self.entries
            .get(script_id as usize)
            .map(|e| e.path.as_slice())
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

    pub config: yu_format::yscf::Yscf,

    pub sysvars: crate::sysvar_abi::SysVarTable,
}

fn convert_v2_labels(
    src: &dyn yu_vfs::DataSource,
    labels: &mut LabelTable,
    table: &yu_format::yscm::CommandTable,
    key: [u8; 4],
) -> Result<(), yu_diag::Diag> {
    use std::collections::BTreeMap;
    let mut offsets_by_script: BTreeMap<u16, Vec<u32>> = BTreeMap::new();
    for label in &mut labels.labels {
        let script_id = label.script_id;
        if !offsets_by_script.contains_key(&script_id) {
            let path = format!("ysbin/yst{script_id:05}.ybn");
            let bytes = read(src, path.as_bytes(), "label target script")?;
            let offsets = yu_format::ystb::v2_code_offsets(&bytes, &key, table, path.as_bytes())
                .map_err(|d| wrap_table(&path, d))?;
            offsets_by_script.insert(script_id, offsets);
        }
        let offsets = offsets_by_script.get(&script_id).expect("just inserted");
        let pc = offsets.binary_search(&label.pc).map_err(|_| {
            diag::fatal(
                code::table::INCOMPLETE,
                Boundary::Table,
                format!(
                    "ysl.ybn: label `{}`'s offset {:#x} is not an instruction start of script {}",
                    label.name, label.pc, script_id
                ),
            )
            .at_table("ysl.ybn")
        })?;
        label.pc = u32::try_from(pc).unwrap_or(u32::MAX);
    }
    Ok(())
}

fn read(src: &dyn yu_vfs::DataSource, path: &[u8], what: &str) -> Result<Vec<u8>, yu_diag::Diag> {
    let key = yu_vfs::LookupKey::new(path, yu_vfs::Codec::Cp932).map_err(|d| {
        diag::fatal(
            code::table::MISSING,
            Boundary::Table,
            format!("{what}: invalid path ({})", String::from_utf8_lossy(path)),
        )
        .caused_by(d)
    })?;
    src.open(&key).map_err(|d| {
        diag::fatal(
            code::table::MISSING,
            Boundary::Table,
            format!(
                "{what}: required table `{}` does not exist (A5: missing tables refuse startup)",
                String::from_utf8_lossy(path)
            ),
        )
        .caused_by(d)
    })
}
