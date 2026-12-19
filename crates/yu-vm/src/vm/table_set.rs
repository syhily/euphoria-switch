use std::collections::BTreeMap;

use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::tables::BootTables;
use yu_model::tables::LabelTable;
use yu_model::tables::ScriptFile;
use yu_model::tables::ScriptList;
use yu_model::tables::VarImage;
use yu_model::tables::YscmTable;
use yu_model::tables::wrap_table;

#[derive(Clone)]
pub struct TableSet {
    pub boot: BootTables,
    pub scripts: Vec<Option<Box<ScriptFile>>>,

    pub script_paths: BTreeMap<u32, Vec<u8>>,
    pub key: [u8; 4],
}

impl TableSet {
    pub fn load(src: &dyn yu_vfs::DataSource, key: [u8; 4]) -> Result<Self, yu_diag::Diag> {
        Self::load_with_leniency(src, key, false)
    }

    pub fn load_lenient(src: &dyn yu_vfs::DataSource, key: [u8; 4]) -> Result<Self, yu_diag::Diag> {
        Self::load_with_leniency(src, key, true)
    }

    pub(super) fn load_with_leniency(
        src: &dyn yu_vfs::DataSource,
        key: [u8; 4],
        yscf_lenient: bool,
    ) -> Result<Self, yu_diag::Diag> {
        let yscm = YscmTable::from_format(
            yu_format::script::yscm::CommandTable::parse(&read(src, b"ysbin/ysc.ybn", "ysc")?, b"ysbin/ysc.ybn")
                .map_err(|d| wrap_table("ysc.ybn", d))?,
        )?;
        let mut labels = LabelTable::from_format(
            yu_format::script::yslb::YslLabels::parse(&read(src, b"ysbin/ysl.ybn", "ysl")?, b"ysbin/ysl.ybn")
                .map_err(|d| wrap_table("ysl.ybn", d))?,
        )?;

        if yu_format::script::ystb::is_v2(labels.version) {
            convert_v2_labels(src, &mut labels, &yscm.format, key)?;
        }
        let vars = VarImage::from_format(
            yu_format::script::ysvr::VarDecls::parse(&read(src, b"ysbin/ysv.ybn", "ysv")?, b"ysbin/ysv.ybn")
                .map_err(|d| wrap_table("ysv.ybn", d))?,
        )?;
        let scripts = ScriptList::from_format(
            yu_format::script::ystl::ScriptList::parse(
                &read(src, b"ysbin/yst_list.ybn", "yst_list")?,
                b"ysbin/yst_list.ybn",
            )
            .map_err(|d| wrap_table("yst_list.ybn", d))?,
        )?;
        let yscfg_bytes = read(src, b"ysbin/yscfg.ybn", "yscfg")?;
        let config = if yscf_lenient {
            yu_format::script::yscf::Yscf::parse_lenient(&yscfg_bytes, b"ysbin/yscfg.ybn")
        } else {
            yu_format::script::yscf::Yscf::parse(&yscfg_bytes, b"ysbin/yscfg.ybn")
        }
        .map_err(|d| wrap_table("yscfg.ybn", d))?;

        let sysvars = yu_model::sysvar_abi::SysVarTable::builtin_abi();
        sysvars.verify_against_ysvr(&vars)?;

        yu_model::tables::required_commands(&yscm)?;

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
                sysvars,
            },
            scripts: Vec::new(),
            script_paths,
            key,
        })
    }

    pub fn load_script(&mut self, src: &dyn yu_vfs::DataSource, script_id: u32) -> Result<&ScriptFile, yu_diag::Diag> {
        if self.script(script_id).is_none() {
            let path = format!("ysbin/yst{script_id:05}.ybn");
            let bytes = read(src, path.as_bytes(), "script")?;
            let file = ScriptFile::parse_with_table(script_id, &bytes, self.key, &self.boot.yscm.format)?;
            let index = script_id as usize;
            if self.scripts.len() <= index {
                self.scripts.resize_with(index + 1, || None);
            }
            self.scripts[index] = Some(Box::new(file));
        }
        Ok(self.script(script_id).expect("just inserted"))
    }

    pub fn script(&self, script_id: u32) -> Option<&ScriptFile> {
        self.scripts.get(script_id as usize).and_then(|file| file.as_deref())
    }

    pub fn script_path(&self, script_id: u32) -> String {
        self.script_paths
            .get(&script_id)
            .map(|p| String::from_utf8_lossy(p).into_owned())
            .unwrap_or_else(|| format!("yst{script_id:05}.ybn"))
    }
}

pub(super) fn convert_v2_labels(
    src: &dyn yu_vfs::DataSource,
    labels: &mut LabelTable,
    table: &yu_format::script::yscm::CommandTable,
    key: [u8; 4],
) -> Result<(), yu_diag::Diag> {
    use std::collections::BTreeMap;

    let mut offsets_by_script: BTreeMap<u16, Vec<u32>> = BTreeMap::new();
    for label in &mut labels.labels {
        let script_id = label.script_id;
        if let std::collections::btree_map::Entry::Vacant(e) = offsets_by_script.entry(script_id) {
            let path = format!("ysbin/yst{script_id:05}.ybn");
            let bytes = read(src, path.as_bytes(), "label target script")?;
            let offsets = yu_format::script::ystb::v2_code_offsets(&bytes, &key, table, path.as_bytes())
                .map_err(|d| wrap_table(&path, d))?;
            e.insert(offsets);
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
    let key = yu_vfs::LookupKey::new(path, yu_format::Codec::Cp932).map_err(|d| {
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
