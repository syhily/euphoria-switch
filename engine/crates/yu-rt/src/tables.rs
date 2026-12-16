use std::collections::BTreeMap;

use yu_log::Boundary;

use crate::value::ElemType;
use crate::{code, diag};

pub const DEFAULT_SCRIPT_KEY: [u8; 4] = yu_format::key::DEFAULT_KEY_BYTES;

fn wrap_table(what: &str, cause: yu_log::Diag) -> yu_log::Diag {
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
    pub fn from_format(fmt: yu_format::yscm::CommandTable) -> Result<Self, yu_log::Diag> {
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
    pub fn from_format(fmt: yu_format::yslb::YslLabels) -> Result<Self, yu_log::Diag> {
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
    pub fn from_format(fmt: yu_format::ysvr::VarDecls) -> Result<Self, yu_log::Diag> {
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

fn decode_str_init(raw: &[u8]) -> Vec<u8> {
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
    pub fn from_format(fmt: yu_format::ystl::ScriptList) -> Result<Self, yu_log::Diag> {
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
pub struct ScriptFile {
    pub script_id: u32,
    pub version: u32,
    pub groups: Vec<GroupRec>,
    pub windows: Vec<WindowRec>,

    first_window: Vec<usize>,

    pool: Vec<u8>,

    part4: Vec<u8>,

    code_offsets: Vec<u32>,

    window_offsets: Vec<u32>,
}

impl ScriptFile {
    pub fn parse(script_id: u32, data: &[u8], key: [u8; 4]) -> Result<Self, yu_log::Diag> {
        let origin = format!("ysbin/yst{script_id:05}.ybn");
        let segs = yu_format::ystb::Segments::decrypt(data, &key, origin.as_bytes())
            .map_err(|d| wrap_table(&origin, d))?;
        Self::from_segments(script_id, segs)
    }

    pub fn parse_with_table(
        script_id: u32,
        data: &[u8],
        key: [u8; 4],
        table: &yu_format::yscm::CommandTable,
    ) -> Result<Self, yu_log::Diag> {
        let origin = format!("ysbin/yst{script_id:05}.ybn");
        let segs =
            yu_format::ystb::Segments::decrypt_with_table(data, &key, table, origin.as_bytes())
                .map_err(|d| wrap_table(&origin, d))?;
        Self::from_segments(script_id, segs)
    }

    fn from_segments(
        script_id: u32,
        segs: yu_format::ystb::Segments,
    ) -> Result<Self, yu_log::Diag> {
        let count = segs.count as usize;
        let mut groups = Vec::with_capacity(count);
        let mut first_window = Vec::with_capacity(count);
        let mut acc = 0usize;
        for i in 0..count {
            let b = &segs.inst[i * 4..i * 4 + 4];
            let g = GroupRec {
                opcode: b[0],
                window_count: b[1],
                param: u16::from_le_bytes([b[2], b[3]]),
            };
            first_window.push(acc);
            acc += g.window_count as usize;
            groups.push(g);
        }
        let windows: Vec<WindowRec> = segs
            .args_index
            .chunks_exact(12)
            .map(WindowRec::from_bytes)
            .collect();
        let code_offsets = segs.code_offsets;
        let mut window_offsets: Vec<u32> = windows.iter().map(|w| w.offset).collect();
        window_offsets.sort_unstable();
        window_offsets.dedup();
        let mut pool = segs.args_data;
        pool.extend_from_slice(&segs.line_numbers);
        Ok(Self {
            script_id,
            version: segs.version,
            groups,
            windows,
            first_window,
            pool,
            part4: segs.line_numbers,
            code_offsets,
            window_offsets,
        })
    }

    pub fn group_count(&self) -> usize {
        self.groups.len()
    }

    pub fn group(&self, pc: usize) -> Option<&GroupRec> {
        self.groups.get(pc)
    }

    pub(crate) fn window_start(&self, pc: usize) -> Option<usize> {
        self.first_window.get(pc).copied()
    }

    pub fn group_windows(&self, pc: usize) -> &[WindowRec] {
        let Some(&start) = self.first_window.get(pc) else {
            return &[];
        };
        let n = self.groups[pc].window_count as usize;
        &self.windows[start..start + n]
    }

    pub fn window_payload(&self, w: &WindowRec) -> Option<&[u8]> {
        let start = w.offset as usize;
        let end = start.checked_add(w.length as usize)?;
        self.pool.get(start..end)
    }

    pub fn window_payload_with_tail(&self, w: &WindowRec) -> Option<(&[u8], &[u8])> {
        let start = w.offset as usize;
        let end = start.checked_add(w.length as usize)?;
        let window = self.pool.get(start..end)?;
        let next = self
            .next_window_offset(start)
            .unwrap_or(self.pool.len())
            .min(self.pool.len());
        let tail = self.pool.get(end..next.max(end))?;
        Some((window, tail))
    }

    fn next_window_offset(&self, start: usize) -> Option<usize> {
        let index = self
            .window_offsets
            .partition_point(|&offset| (offset as usize) <= start);
        self.window_offsets
            .get(index)
            .map(|&offset| offset as usize)
    }

    pub fn part4(&self) -> &[u8] {
        &self.part4
    }

    pub fn pool(&self) -> &[u8] {
        &self.pool
    }

    pub fn source_position(&self, pc: usize) -> Option<u32> {
        let off = pc * 4;
        let b = self.part4.get(off..off + 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    #[must_use]
    pub fn is_v2(&self) -> bool {
        yu_format::ystb::is_v2(self.version)
    }

    #[must_use]
    pub fn pc_for_code_offset(&self, offset: u32) -> Option<u32> {
        self.code_offsets
            .binary_search(&offset)
            .ok()
            .and_then(|pc| u32::try_from(pc).ok())
    }

    #[must_use]
    pub fn code_offset_at(&self, pc: usize) -> Option<u32> {
        self.code_offsets.get(pc).copied()
    }

    #[must_use]
    pub fn pc_covering_code_offset(&self, offset: u32) -> Option<u32> {
        match self.code_offsets.binary_search(&offset) {
            Ok(pc) => u32::try_from(pc).ok(),
            Err(0) => None,
            Err(next) => u32::try_from(next - 1).ok(),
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

    pub ycd: Option<crate::ycd::YcdTable>,

    pub sysvars: crate::sysvar_abi::SysVarTable,
}

#[derive(Clone)]
pub struct TableSet {
    pub boot: BootTables,
    pub scripts: Vec<Option<Box<ScriptFile>>>,

    pub script_paths: BTreeMap<u32, Vec<u8>>,
    pub key: [u8; 4],
}

impl TableSet {
    pub fn load(src: &dyn yu_vfs::DataSource, key: [u8; 4]) -> Result<Self, yu_log::Diag> {
        Self::load_from(src, None, key)
    }

    pub fn load_from(
        src: &dyn yu_vfs::DataSource,
        aux: Option<&dyn yu_vfs::DataSource>,
        key: [u8; 4],
    ) -> Result<Self, yu_log::Diag> {
        Self::load_from_with_leniency(src, aux, key, false)
    }

    pub fn load_from_lenient(
        src: &dyn yu_vfs::DataSource,
        aux: Option<&dyn yu_vfs::DataSource>,
        key: [u8; 4],
    ) -> Result<Self, yu_log::Diag> {
        Self::load_from_with_leniency(src, aux, key, true)
    }

    fn load_from_with_leniency(
        src: &dyn yu_vfs::DataSource,
        aux: Option<&dyn yu_vfs::DataSource>,
        key: [u8; 4],
        yscf_lenient: bool,
    ) -> Result<Self, yu_log::Diag> {
        let yscm = YscmTable::from_format(
            yu_format::yscm::CommandTable::parse(
                &read(src, b"ysbin/ysc.ybn", "ysc")?,
                b"ysbin/ysc.ybn",
            )
            .map_err(|d| wrap_table("ysc.ybn", d))?,
        )?;
        let mut labels = LabelTable::from_format(
            yu_format::yslb::YslLabels::parse(
                &read(src, b"ysbin/ysl.ybn", "ysl")?,
                b"ysbin/ysl.ybn",
            )
            .map_err(|d| wrap_table("ysl.ybn", d))?,
        )?;

        if yu_format::ystb::is_v2(labels.version) {
            convert_v2_labels(src, &mut labels, &yscm.format, key)?;
        }
        let vars = VarImage::from_format(
            yu_format::ysvr::VarDecls::parse(
                &read(src, b"ysbin/ysv.ybn", "ysv")?,
                b"ysbin/ysv.ybn",
            )
            .map_err(|d| wrap_table("ysv.ybn", d))?,
        )?;
        let scripts = ScriptList::from_format(
            yu_format::ystl::ScriptList::parse(
                &read(src, b"ysbin/yst_list.ybn", "yst_list")?,
                b"ysbin/yst_list.ybn",
            )
            .map_err(|d| wrap_table("yst_list.ybn", d))?,
        )?;
        let yscfg_bytes = read(src, b"ysbin/yscfg.ybn", "yscfg")?;
        let config = if yscf_lenient {
            yu_format::yscf::Yscf::parse_lenient(&yscfg_bytes, b"ysbin/yscfg.ybn")
        } else {
            yu_format::yscf::Yscf::parse(&yscfg_bytes, b"ysbin/yscfg.ybn")
        }
        .map_err(|d| wrap_table("yscfg.ybn", d))?;

        let ycd_bytes = match read(src, b"system/YSCom/YSCom.ycd", "YSCom.ycd") {
            Ok(b) => Some((b, "system/YSCom/YSCom.ycd".to_string())),
            Err(primary) => match aux {
                Some(aux) => match read(aux, b"system/YSCom/YSCom.ycd", "YSCom.ycd (aux)") {
                    Ok(b) => Some((b, "system/YSCom/YSCom.ycd (aux)".to_string())),
                    Err(_) => {
                        let _ = primary;
                        None
                    }
                },
                None => None,
            },
        };
        let (ycd, sysvars) = match ycd_bytes {
            Some((bytes, path)) => {
                let table = crate::ycd::YcdTable::parse(&bytes)?;
                let sha = crate::sysvar_abi::sha256_hex(&bytes);
                let sysvars = crate::sysvar_abi::SysVarTable::from_ycd(&table, path, sha);
                (Some(table), sysvars)
            }

            None => (None, crate::sysvar_abi::SysVarTable::select_for(&vars)?),
        };

        sysvars.verify_against_ysvr(&vars)?;

        crate::vm::handlers::required_commands(&yscm)?;

        let mut script_paths = BTreeMap::new();
        for e in &scripts.entries {
            script_paths.insert(e.index, e.path.clone());
        }
        Ok(Self {
            boot: BootTables {
                yscm,
                labels,
                vars,
                scripts,
                config,
                ycd,
                sysvars,
            },
            scripts: Vec::new(),
            script_paths,
            key,
        })
    }

    pub fn load_script(
        &mut self,
        src: &dyn yu_vfs::DataSource,
        script_id: u32,
    ) -> Result<&ScriptFile, yu_log::Diag> {
        if self.script(script_id).is_none() {
            let path = format!("ysbin/yst{script_id:05}.ybn");
            let bytes = read(src, path.as_bytes(), "script")?;
            let file =
                ScriptFile::parse_with_table(script_id, &bytes, self.key, &self.boot.yscm.format)?;
            let index = script_id as usize;
            if self.scripts.len() <= index {
                self.scripts.resize_with(index + 1, || None);
            }
            self.scripts[index] = Some(Box::new(file));
        }
        Ok(self.script(script_id).expect("just inserted"))
    }

    pub fn script(&self, script_id: u32) -> Option<&ScriptFile> {
        self.scripts
            .get(script_id as usize)
            .and_then(|file| file.as_deref())
    }

    pub fn script_path(&self, script_id: u32) -> String {
        self.script_paths
            .get(&script_id)
            .map(|p| String::from_utf8_lossy(p).into_owned())
            .unwrap_or_else(|| format!("yst{script_id:05}.ybn"))
    }
}

fn convert_v2_labels(
    src: &dyn yu_vfs::DataSource,
    labels: &mut LabelTable,
    table: &yu_format::yscm::CommandTable,
    key: [u8; 4],
) -> Result<(), yu_log::Diag> {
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

fn read(src: &dyn yu_vfs::DataSource, path: &[u8], what: &str) -> Result<Vec<u8>, yu_log::Diag> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_file_projection_roundtrip() {
        let mut payload = vec![b'M'];
        payload.extend_from_slice(&7u16.to_le_bytes());
        payload.extend_from_slice(b"\"x\"");
        let mut windows = Vec::new();
        windows.extend_from_slice(&[43u8, 0]);

        windows.extend_from_slice(&1u16.to_le_bytes());

        windows.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        windows.extend_from_slice(&0u32.to_le_bytes());
        let mut inst = vec![43u8, 1, 0, 0];
        inst.extend_from_slice(&(windows.len() as u32).to_le_bytes());
        let mut data = Vec::new();
        data.extend_from_slice(b"YSTB");
        data.extend_from_slice(&495u32.to_le_bytes());
        data.extend_from_slice(&1u32.to_le_bytes());
        data.extend_from_slice(&(inst.len() as u32).to_le_bytes());
        data.extend_from_slice(&(windows.len() as u32).to_le_bytes());
        data.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        data.extend_from_slice(&4u32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        let k = [0x11u8, 0x22, 0x33, 0x44];
        let xor = |d: &[u8]| {
            d.iter()
                .enumerate()
                .map(|(i, b)| b ^ k[i % 4])
                .collect::<Vec<u8>>()
        };
        let line_no = 9u32.to_le_bytes();
        data.extend_from_slice(&xor(&inst));
        data.extend_from_slice(&xor(&windows));
        data.extend_from_slice(&xor(&payload));
        data.extend_from_slice(&xor(line_no.as_slice()));
        let sf = ScriptFile::parse(7, &data, k).expect("the synthetic YSTB projection");
        assert_eq!(sf.version, 495);
        assert_eq!(sf.group_count(), 1);
        assert_eq!(sf.group(0).unwrap().opcode, 43);
        assert_eq!(sf.windows.len(), 1);
        let w = sf.group_windows(0)[0];
        assert_eq!((w.kind, w.slot, w.length), (43, 1, payload.len() as u32));
        assert_eq!(sf.window_payload(&w), Some(payload.as_slice()));
        assert_eq!(sf.part4(), line_no.as_slice());
        assert_eq!(sf.source_position(0), Some(9));
    }

    #[test]
    fn ysvr_string_init_decodes_ystb_literal() {
        assert_eq!(
            decode_str_init(b"M\x10\x00\"SCENARIO_START\""),
            b"SCENARIO_START"
        );
        assert_eq!(
            decode_str_init(b"M\x13\x00\"es.ScenarioScript\""),
            b"es.ScenarioScript"
        );

        assert_eq!(decode_str_init(b"M\x02\x00\"\""), b"");
    }

    #[test]
    fn ysvr_string_init_keeps_escapes() {
        assert_eq!(decode_str_init(b"M\x06\x00\"a\\nb\""), b"a\nb");
        assert_eq!(decode_str_init(b"M\x06\x00\"a\\\\b\""), b"a\\b");
    }

    #[test]
    fn ysvr_string_init_non_literal_is_verbatim() {
        assert_eq!(decode_str_init(b"plain"), b"plain");
        assert_eq!(decode_str_init(b"M\x00\x00"), b"M\x00\x00");
    }

    /// `reverse/evidence/sdk_game_map_normalized.json` (generator: `map_normalized.py`, normalized
    /// disassembly with every address wildcarded) — the SDK → `euphoriaHD.exe` function pairs the
    /// game-build harnesses and the address tables of RE-EUPHORIA.md rely on.
    #[test]
    fn game_build_function_pairs_come_from_the_generator() {
        use crate::test_evidence::{get, rows};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_map_normalized.flat.tsv"
        ));
        let game = |sdk: &str| get(&evidence, &format!("{sdk}.game")).trim_matches('"');
        let identical = |sdk: &str| get(&evidence, &format!("{sdk}.identical")) == "true";
        for (sdk, expected) in [
            ("0x421911", "0x421ecd"), // CPU scene compositor
            ("0x453650", "0x454f2c"), // blend table init
            ("0x408320", "0x408670"), // dirty propagation
            ("0x426c74", "0x426734"), // E/A flush
            ("0x457c44", "0x459df4"), // Z-sorted insert
            ("0x429ecc", "0x429954"), // CG[Z] reinsert
            ("0x422b61", "0x423145"), // layer lookup
            ("0x403254", "0x4032f8"), // CPU level startup
            ("0x40d040", "0x40d390"), // presenter
            ("0x42041c", "0x420900"), // CG
            ("0x426fd4", "0x426a20"), // CGACT entry
            ("0x429f19", "0x4299a1"), // CGACT dispatcher
            ("0x42306c", "0x423650"), // loader
            ("0x4374f8", "0x43700c"), // release
            ("0x41d890", "0x41dd74"), // eval int
            ("0x41d8c0", "0x41dda4"), // eval int (float record)
            ("0x404208", "0x4042b8"), // scheduler
            ("0x440714", "0x4413f0"), // MATH
        ] {
            assert_eq!(game(sdk), expected, "{sdk}");
        }
        for (sdk, _) in [
            ("0x421911", ()),
            ("0x408320", ()),
            ("0x40d040", ()),
            ("0x404208", ()),
        ] {
            assert!(identical(sdk), "{sdk} keeps its normalized shape");
        }
        // 0x65 and 0x67 share one prologue with their siblings and pair by address order.
        for sdk in ["0x41cf04", "0x41cccc"] {
            assert_eq!(
                get(&evidence, &format!("{sdk}.paired_by")).trim_matches('"'),
                "order",
                "{sdk}"
            );
        }
        assert_eq!(game("0x41cf04"), "0x41d3dc");
        assert_eq!(game("0x41cdc4"), "0x41d290");
        assert_eq!(game("0x41cccc"), "0x41d18c");
        assert_eq!(game("0x41cb9c"), "0x41d054");
        // The eval entry for floats changed body in the 2014 build: no shape pair.
        assert_eq!(get(&evidence, "0x41d940.game"), "null");
    }

    /// `reverse/evidence/sdk_game_address_check.json` (`check_game_addresses.py`): every code,
    /// kernel and worker address of the game harness `G` table equals its generated twin, and
    /// the data addresses the generators cannot pair yet are exactly the listed ones.
    #[test]
    fn game_harness_addresses_are_generator_backed() {
        use crate::test_evidence::{get, rows};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(get(&evidence, "summary.code_total"), "28");
        assert_eq!(get(&evidence, "summary.code"), "28");
        // The float evaluator (body changed in 2014) is the one code entry the matchers cannot
        // pair: its twin comes from the game's own startup code.
        assert_eq!(get(&evidence, "code.eval_flt.source"), "\"startup-table\"");
        assert_eq!(get(&evidence, "summary.kernels"), "4");
        assert_eq!(get(&evidence, "summary.workers"), "7");
        // The compositor twin (`uc_compositor_game.py`): every entry point, job-block field and
        // image displacement is a generated pair; the 1-argument flush entry is the byte-identical
        // stub in front of the mapped body.
        for (section, total) in [
            ("compositor_code", "8"),
            ("compositor_job", "10"),
            ("compositor_img", "14"),
        ] {
            assert_eq!(get(&evidence, &format!("summary.{section}_total")), total);
            assert_eq!(
                get(&evidence, &format!("summary.{section}")),
                total,
                "{section}"
            );
        }
        assert_eq!(
            get(&evidence, "compositor_code.FLUSH_EA.entry_stub_identical"),
            "true"
        );
        assert_eq!(
            get(&evidence, "compositor_code.FLUSH_EA.entry_offset"),
            "-4"
        );
        assert_eq!(
            get(&evidence, "compositor_code.FLUSH_EA.generated"),
            "\"0x426734\""
        );
        assert_eq!(get(&evidence, "compositor_img.FLAG.sdk"), "\"0x7e\"");
        assert_eq!(get(&evidence, "compositor_img.FLAG.harness"), "\"0x86\"");
        // Dispatcher-only handlers derived from a paired neighbour (shape-verified by game_map).
        assert_eq!(get(&evidence, "summary.derived_total"), "12");
        assert_eq!(get(&evidence, "summary.derived"), "12");
        for key in [
            "cgend_handler",
            "cginfo_handler",
            "cginfo_value_read",
            "vfs_lookup",
            "new_layer_alloc",
            "main_loop_pc_read",
            "text_step_entry",
            "root_layer_init_entry",
            "root_layer_new_call",
            "root_image_new_call",
            "text_page_zerofill_call",
            "text_page_clear_setup",
        ] {
            assert_eq!(
                get(&evidence, &format!("derived.{key}.ok")),
                "true",
                "{key}"
            );
            assert_ne!(
                get(&evidence, &format!("derived.{key}.sdk")),
                get(&evidence, &format!("derived.{key}.game"))
            );
        }
        // The instruction-derived sites RE-EUPHORIA.md §1 quotes: the scheduler loop's ctx+0x8014
        // read, the text-step entry, the root-layer creation call and the page-break zerofill.
        for (key, game) in [
            ("main_loop_pc_read", "0x404416"),
            ("text_step_entry", "0x404860"),
            ("root_layer_init_entry", "0x45af58"),
            ("root_layer_new_call", "0x45af64"),
            ("root_image_new_call", "0x45af73"),
            ("text_page_zerofill_call", "0x4048ea"),
            ("text_page_clear_setup", "0x4048d8"),
            ("new_layer_alloc", "0x4032d4"),
        ] {
            assert_eq!(
                get(&evidence, &format!("derived.{key}.game")),
                format!("\"{game}\""),
                "{key}"
            );
        }
        // The command-handler tables are the cluster of `mov [slot], imm32` stores whose
        // immediates announce their own slot's command id (no hand-kept base).
        assert_eq!(get(&evidence, "summary.handler_table_ok"), "1");
        assert_eq!(get(&evidence, "handler_table.sdk.base"), "\"0x788ba0\"");
        assert_eq!(get(&evidence, "handler_table.sdk.writer"), "\"0x454628\"");
        assert_eq!(get(&evidence, "handler_table.game.base"), "\"0x78a940\"");
        assert_eq!(get(&evidence, "handler_table.game.writer"), "\"0x456006\"");
        assert_eq!(get(&evidence, "handler_table.sdk.entries"), "95");
        assert_eq!(get(&evidence, "handler_table.game.entries"), "100");
        // Keyword numbers the handlers read through arg_types: CGINFO's LET/SET/SET2 moved one
        // keyword later in the 2014 runtime (the port identifies keywords by name, so this is a
        // harness concern; the game evidence is recorded with the game numbers).
        assert_eq!(get(&evidence, "summary.paired_total"), "32");
        assert_eq!(get(&evidence, "summary.paired"), "32");
        for name in [
            "dxdraw_presenter",
            "d3d_presenter",
            "cg_sub_dispatcher",
            "cginfo_value_read",
            "scheduler_loop",
            "taskend_unlink",
            "dirty_propagate",
            "touch",
            "release",
            "cg_handler",
            "init",
            "save_serializer",
            "image_ctor",
            "frame_entry",
            "pre_tick",
            "window_compose",
            "frame_pace",
            "fullscreen_menu",
            "window_present",
            "fps_draw_inc",
            "dirty_clear_tree",
            "compose",
            "ea_flush",
            "masked_kernel",
            "scheduler_rerun",
            "sound_volume",
            "movie_volume",
            "sound_pan",
            "path_resolver",
            "transition2_kernel",
            "transition2_lut",
            "transition2_blend",
        ] {
            assert_eq!(
                get(&evidence, &format!("paired.{name}.ok")),
                "true",
                "{name}"
            );
        }
        // The command-handler table (both startups fill it with `mov [slot], imm32`; indexed by
        // command id): the 2014 command set inserts command 77, so every 0.474 command from 77 on
        // sits one slot later in the game; 50 handlers witness it through an identical (or
        // keyword-extended) keyword structure, and the game adds commands 77 and 99.
        assert_eq!(get(&evidence, "summary.handlers_total"), "89");
        assert_eq!(get(&evidence, "summary.handlers"), "89");
        let mut same_or_extended = 0;
        let cmds: Vec<usize> = evidence
            .iter()
            .filter_map(|(path, _)| {
                path.strip_prefix("handlers.")
                    .and_then(|rest| rest.strip_suffix(".sdk"))
                    .and_then(|cmd| cmd.parse().ok())
            })
            .collect();
        assert_eq!(cmds.len(), 89);
        for cmd in cmds {
            let base = format!("handlers.{cmd}");
            assert_ne!(
                get(&evidence, &format!("{base}.sdk")),
                get(&evidence, &format!("{base}.game"))
            );
            let shift = usize::from(cmd >= 77);
            assert_eq!(
                get(&evidence, &format!("{base}.game_command")),
                (cmd + shift).to_string()
            );
            if matches!(
                get(&evidence, &format!("{base}.structure")).trim_matches('"'),
                "same" | "extended"
            ) {
                same_or_extended += 1;
            }
        }
        assert_eq!(
            same_or_extended, 50,
            "handlers with an identical or extended keyword structure"
        );
        assert_eq!(get(&evidence, "game_extra_commands.77.command"), "77");
        assert_eq!(get(&evidence, "game_extra_commands.99.command"), "99");
        assert_eq!(
            get(&evidence, "game_extra_commands.77.game"),
            "\"0x449594\""
        );
        assert_eq!(get(&evidence, "handlers.84.game"), "\"0x44d3b8\"");
        assert_eq!(get(&evidence, "handlers.87.game"), "\"0x44f814\"");
        // Evaluator dispatch table as the game's own startup writes it and the CRT helpers the
        // command harness hooks (float evaluator 0x41d940 -> 0x41de24 is only reachable this way).
        assert_eq!(get(&evidence, "summary.evaluators_total"), "16");
        assert_eq!(get(&evidence, "summary.evaluators"), "16");
        assert_eq!(get(&evidence, "evaluators.0x7e064c.game"), "\"0x41de24\"");
        assert_eq!(get(&evidence, "evaluators.0x7e0648.game"), "\"0x41ddf8\"");
        assert_eq!(get(&evidence, "evaluators.0x7e0670.game"), "\"0x41dc28\"");
        assert_eq!(get(&evidence, "evaluators.0x7e067c.game"), "\"0x41dd40\"");
        // The error reporters behind the `--game` suites' 0.474 labels (dispatcher operand pairs).
        assert_eq!(get(&evidence, "summary.error_reporters_total"), "5");
        assert_eq!(get(&evidence, "summary.error_reporters"), "5");
        assert_eq!(
            get(&evidence, "error_reporters.0x45cb10.game"),
            "\"0x45eef0\""
        );
        assert_eq!(
            get(&evidence, "error_reporters.0x40cb98.game"),
            "\"0x40cee8\""
        );
        assert_eq!(get(&evidence, "summary.crt"), "5");
        for name in [
            "operator_new",
            "operator_delete",
            "getptd",
            "buffer_allocator",
            "free_iat",
        ] {
            assert_eq!(get(&evidence, &format!("crt.{name}.ok")), "true", "{name}");
        }
        // The D3D presenter's twin is the byte-identical body at 0x45ba18 (the hand note
        // 0x45bb20 was a mid-function address).
        assert_eq!(get(&evidence, "paired.d3d_presenter.game"), "\"0x45ba18\"");
        assert_eq!(get(&evidence, "summary.keywords"), "3");
        for (name, sdk, game) in [
            ("let", "20", "21"),
            ("set", "21", "22"),
            ("set2", "22", "23"),
        ] {
            assert_eq!(get(&evidence, &format!("keywords.{name}.sdk")), sdk);
            assert_eq!(get(&evidence, &format!("keywords.{name}.game")), game);
            assert_eq!(get(&evidence, &format!("keywords.{name}.ok")), "true");
        }
        // Every code and data entry of the game harness table pairs: the three keyword-table
        // pointers (`kw_names` / `kw_types` / `kw_strs`) are the decoder's own operand pairs
        // (its lockstep resynchronisation; the map record diverges before those reads).
        assert_eq!(get(&evidence, "summary.data_total"), "38");
        assert_eq!(get(&evidence, "summary.data"), "38");
        let unpaired: [(&str, &str); 0] = [];
        let mut seen: Vec<(&str, &str)> = Vec::new();
        for (path, value) in &evidence {
            for kind in ["code", "data"] {
                if let Some((key, "ok")) = path
                    .strip_prefix(&format!("{kind}."))
                    .and_then(|r| r.rsplit_once('.'))
                {
                    // Data entries are arrays in the JSON: `data.<key>.<index>.ok`.
                    let key = key
                        .rsplit_once('.')
                        .filter(|(_, i)| i.chars().all(|c| c.is_ascii_digit()))
                        .map_or(key, |(k, _)| k);
                    if value == "false" && !seen.contains(&(kind, key)) {
                        seen.push((kind, key));
                    }
                }
            }
        }
        seen.sort();
        let mut expected: Vec<(&str, &str)> = unpaired.to_vec();
        expected.sort();
        assert_eq!(
            seen, expected,
            "the unpaired list is exactly the recorded gap"
        );
    }
}
