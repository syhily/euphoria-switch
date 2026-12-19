use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;

use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::face::FaceId;
use crate::face::FaceOrigin;
use crate::face::FaceStyle;
use crate::source::FaceRecord;
use crate::source::FontSource;
use crate::source::normalize_name;
use crate::source::source_path_of;

impl FontSource {
    pub fn from_bytes(bytes: impl Into<Arc<Vec<u8>>>, origin: FaceOrigin) -> Result<Self, Diag> {
        let bytes: Arc<Vec<u8>> = bytes.into();
        let mut db = fontdb::Database::new();
        let before = db.len();
        db.load_font_source(fontdb::Source::Binary(bytes));
        if db.len() == before {
            return Err(
                Diag::fatal(code::font::BAD_FACE, Boundary::Data).with_detail("font bytes contain no sfnt/TTC face")
            );
        }
        let ids: Vec<fontdb::ID> = db.faces().map(|f| f.id).collect();
        let mut faces = Vec::new();
        let mut by_db = HashMap::new();
        for id in ids {
            let Some(info) = db.face(id) else { continue };
            let families: Vec<String> = info.families.iter().map(|(n, _)| n.clone()).collect();
            let family_key = families.first().map(|n| normalize_name(n)).unwrap_or_default();
            let record = FaceRecord {
                db_id: id,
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
                origin,
                source_path: source_path_of(&info.source),
            };
            by_db.insert(id, FaceId(faces.len() as u32));
            faces.push(record);
        }
        if faces.is_empty() {
            return Err(Diag::fatal(code::font::BAD_FACE, Boundary::Data).with_detail("fontdb exposed no usable face"));
        }
        Ok(Self {
            db,
            faces,
            by_db,
            origin,
            catalog: Vec::new(),
            family_index: HashMap::new(),
            embedded_family_index: HashMap::new(),
            default_hit: None,
            default_face_id: None,
            data_cache: Mutex::new(HashMap::new()),
            bold_cache: Mutex::new(HashMap::new()),
        }
        .finish())
    }

    pub fn from_file(path: impl AsRef<std::path::Path>) -> Result<Self, Diag> {
        let path = path.as_ref();
        let bytes = std::fs::read(path).map_err(|e| {
            Diag::fatal(code::font::IO, Boundary::Platform)
                .with_detail(format!("cannot read font {}: {e}", path.display()))
        })?;
        Self::from_bytes(bytes, FaceOrigin::Embedded)
    }
}

impl FontSource {
    pub fn load_with_extra_bytes(extra: &[Arc<Vec<u8>>]) -> Result<Self, Diag> {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        for bytes in extra {
            db.load_font_source(fontdb::Source::Binary(bytes.clone()));
        }
        if db.is_empty() {
            return Err(Self::empty_source_error());
        }
        let mut faces = Vec::new();
        let mut by_db = HashMap::new();
        for info in db.faces() {
            let families: Vec<String> = info.families.iter().map(|(n, _)| n.clone()).collect();
            let family_key = families.first().map(|n| normalize_name(n)).unwrap_or_default();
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

                origin: if matches!(info.source, fontdb::Source::File(_)) {
                    FaceOrigin::System
                } else {
                    FaceOrigin::Embedded
                },
                source_path: source_path_of(&info.source),
            });
        }
        if faces.is_empty() {
            return Err(Diag::fatal(code::font::BAD_FACE, Boundary::Data).with_detail("fontdb exposed no usable face"));
        }
        Ok(Self {
            db,
            faces,
            by_db,
            origin: FaceOrigin::System,
            catalog: Vec::new(),
            family_index: HashMap::new(),
            embedded_family_index: HashMap::new(),
            default_hit: None,
            default_face_id: None,
            data_cache: Mutex::new(HashMap::new()),
            bold_cache: Mutex::new(HashMap::new()),
        }
        .finish())
    }

    pub fn load_system_fonts() -> Result<Self, Diag> {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        if db.is_empty() {
            return Err(Diag::fatal(code::font::MISSING, Boundary::Platform)
                .with_detail("system font enumeration returned zero faces"));
        }
        let mut faces = Vec::new();
        let mut by_db = HashMap::new();
        for info in db.faces() {
            let families: Vec<String> = info.families.iter().map(|(n, _)| n.clone()).collect();
            let family_key = families.first().map(|n| normalize_name(n)).unwrap_or_default();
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
                origin: FaceOrigin::System,
                source_path: source_path_of(&info.source),
            });
        }
        Ok(Self {
            db,
            faces,
            by_db,
            origin: FaceOrigin::System,
            catalog: Vec::new(),
            family_index: HashMap::new(),
            embedded_family_index: HashMap::new(),
            default_hit: None,
            default_face_id: None,
            data_cache: Mutex::new(HashMap::new()),
            bold_cache: Mutex::new(HashMap::new()),
        }
        .finish())
    }
}
