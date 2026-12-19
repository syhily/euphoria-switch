mod catalog;
mod data;
mod load;
mod query;
mod resolve;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::PoisonError;

use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::face::FaceId;
use crate::face::FaceInfo;
use crate::face::FaceOrigin;
use crate::face::FaceStyle;
use crate::face::FamilyEntry;
use crate::face::ResolvedFace;
use crate::style::Italic;

fn source_path_of(source: &fontdb::Source) -> Option<PathBuf> {
    match source {
        fontdb::Source::File(path) => Some(path.clone()),
        _ => None,
    }
}

pub const ENGINE_DEFAULT_FAMILIES: &[&str] = &[
    "ＭＳ ゴシック",
    "標準ゴシック",
    "ＭＳ Ｐゴシック",
    "ＭＳ 明朝",
    "標準明朝",
];

pub struct FontSource {
    pub(crate) db: fontdb::Database,
    pub(crate) faces: Vec<FaceRecord>,
    pub(crate) by_db: HashMap<fontdb::ID, FaceId>,
    pub(crate) origin: FaceOrigin,

    pub(crate) catalog: Vec<FamilyEntry>,

    pub(crate) family_index: HashMap<String, (FaceId, (u8, u8, u32))>,

    pub(crate) embedded_family_index: HashMap<String, (FaceId, (u8, u8, u32))>,

    pub(crate) default_hit: Option<&'static str>,
    pub(crate) default_face_id: Option<FaceId>,

    pub(crate) data_cache: Mutex<HashMap<PathBuf, Arc<Vec<u8>>>>,

    pub(crate) bold_cache: Mutex<HashMap<FaceId, bool>>,
}

#[derive(Clone, Debug)]
pub struct FaceRecord {
    db_id: fontdb::ID,
    families: Vec<String>,
    family_key: String,
    post_script_name: String,
    weight: u16,
    style: FaceStyle,
    index: u32,
    origin: FaceOrigin,
    source_path: Option<PathBuf>,
}

pub type SharedFaceData = Arc<dyn AsRef<[u8]> + Sync + Send>;

impl std::fmt::Debug for FontSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontSource")
            .field("faces", &self.faces.len())
            .field("origin", &self.origin)
            .finish()
    }
}

#[must_use]
pub fn families_from_bytes(bytes: &[u8]) -> Vec<String> {
    let mut db = fontdb::Database::new();
    db.load_font_data(bytes.to_vec());
    let mut out = Vec::new();
    for info in db.faces() {
        for (name, _) in &info.families {
            if !out.iter().any(|seen: &String| seen == name) {
                out.push(name.clone());
            }
        }
    }
    out
}

pub fn parse_kern_format0(table: &[u8], left: u16, right: u16) -> Option<i16> {
    let u16_at = |at: usize| -> Option<u16> { table.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]])) };
    let n_tables = u16_at(2)?;
    let mut at = 4usize;
    for _ in 0..n_tables {
        let length = u16_at(at + 2)? as usize;
        let coverage = u16_at(at + 4)?;
        let format = (coverage >> 8) as u8;
        if format == 0 && length >= 14 {
            let n_pairs = u16_at(at + 6)? as usize;
            let mut p = at + 14;
            for _ in 0..n_pairs {
                let l = u16_at(p)?;
                let r = u16_at(p + 2)?;
                let v = u16_at(p + 4)? as i16;
                if l == left && r == right {
                    return Some(v);
                }
                p += 6;
            }
        }
        at = at.checked_add(length)?;
        if at > table.len() {
            return None;
        }
    }
    None
}

#[must_use]
pub fn normalize_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        let c = match ch {
            '\u{ff01}'..='\u{ff5e}' => char::from_u32(ch as u32 - 0xfee0).unwrap_or(ch),
            _ => ch,
        };
        if c.is_whitespace() || c == '-' || c == '_' {
            continue;
        }
        for l in c.to_lowercase() {
            out.push(l);
        }
    }
    out
}
