use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;

use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::face::FaceId;
use crate::face::FaceStyle;
use crate::sheet::SheetFamily;
use crate::source::FaceRecord;
use crate::source::FontSource;
use crate::source::normalize_name;
use crate::source::source_path_of;

impl FontSource {
    pub fn from_bytes(bytes: impl Into<Arc<Vec<u8>>>) -> Result<Self, Diag> {
        let mut db = fontdb::Database::new();
        db.load_font_source(fontdb::Source::Binary(bytes.into()));
        if db.is_empty() {
            return Err(
                Diag::fatal(code::font::BAD_FACE, Boundary::Data).with_detail("font bytes contain no sfnt/TTC face")
            );
        }
        Self::from_db(db).ok_or_else(|| {
            Diag::fatal(code::font::BAD_FACE, Boundary::Data).with_detail("fontdb exposed no usable face")
        })
    }

    pub fn from_embedded_bytes_list(extra: &[Arc<Vec<u8>>]) -> Result<Self, Diag> {
        let mut db = fontdb::Database::new();
        for bytes in extra {
            db.load_font_source(fontdb::Source::Binary(bytes.clone()));
        }
        if db.is_empty() {
            return Err(Self::empty_source_error());
        }
        let mut source = Self::from_db(db).ok_or_else(|| {
            Diag::fatal(code::font::BAD_FACE, Boundary::Data).with_detail("embedded fonts exposed no usable face")
        })?;
        source.ensure_default_face();
        Ok(source)
    }

    pub(crate) fn empty_source_error() -> Diag {
        Diag::fatal(code::font::MISSING, Boundary::Platform).with_detail("font source holds no faces")
    }

    pub(crate) fn ensure_default_face(&mut self) {
        if self.default_face_id.is_none() {
            self.default_face_id = self.catalog.first().map(|entry| entry.face);
        }
    }

    pub(crate) fn add_sheet_families(&mut self, families: &[SheetFamily]) {
        self.ensure_default_face();
        let Some(backing) = self.default_face_id else {
            return;
        };
        let backing = self.faces[backing.0 as usize].clone();
        let mut added = false;
        for family in families {
            if self.find_family(&family.name).is_some() {
                continue;
            }
            self.faces.push(FaceRecord {
                db_id: backing.db_id,
                families: vec![family.name.clone()],
                family_key: normalize_name(&family.name),
                post_script_name: family.name.clone(),
                weight: backing.weight,
                style: backing.style,
                index: backing.index,
                source_path: backing.source_path.clone(),
                units_per_em: family.units_per_em,
                ascender: family.ascender,
            });
            added = true;
        }
        if added {
            self.rebuild_indexes();
            self.ensure_default_face();
        }
    }

    fn from_db(db: fontdb::Database) -> Option<Self> {
        if db.is_empty() {
            return None;
        }
        let mut faces = Vec::new();
        let mut by_db = HashMap::new();
        for info in db.faces() {
            let families: Vec<String> = info.families.iter().map(|(n, _)| n.clone()).collect();
            let family_key = families.first().map_or_else(String::new, |n| normalize_name(n));
            by_db.insert(info.id, FaceId(faces.len() as u32));
            faces.push(FaceRecord {
                db_id: info.id,
                families,
                family_key,
                post_script_name: info.post_script_name.clone(),
                weight: info.weight.0,
                style: match info.style {
                    fontdb::Style::Normal => FaceStyle::Normal,
                    fontdb::Style::Italic => FaceStyle::Italic,
                    fontdb::Style::Oblique => FaceStyle::Oblique,
                },
                index: info.index,
                source_path: source_path_of(&info.source),
                units_per_em: 0,
                ascender: 0,
            });
        }
        if faces.is_empty() {
            return None;
        }
        let mut source = Self {
            db,
            faces,
            by_db,
            catalog: Vec::new(),
            family_index: HashMap::new(),
            default_hit: None,
            default_face_id: None,
            data_cache: Mutex::new(HashMap::new()),
            bold_cache: Mutex::new(HashMap::new()),
            glyph_index_cache: Mutex::new(HashMap::new()),
        };
        source.rebuild_indexes();
        Some(source)
    }
}
