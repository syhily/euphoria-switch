use std::collections::BTreeMap;

use yu_diag::Boundary;

use crate::code;
use crate::diag;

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
    pub fn from_format(fmt: yu_format::script::yslb::YslLabels) -> Result<Self, yu_diag::Diag> {
        let mut by_name = BTreeMap::new();
        let mut labels = Vec::with_capacity(fmt.entries.len());
        for (i, e) in fmt.entries.iter().enumerate() {
            if by_name.insert(e.name.clone(), i).is_some() {
                return Err(diag::fatal(
                    code::table::INCOMPLETE,
                    Boundary::Table,
                    format!("ysl.ybn: duplicate label name `{}`", String::from_utf8_lossy(&e.name)),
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
