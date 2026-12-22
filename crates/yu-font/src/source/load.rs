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
        let mut db = fontdb::Database::new();
        db.load_font_source(fontdb::Source::Binary(bytes.into()));
        if db.is_empty() {
            return Err(
                Diag::fatal(code::font::BAD_FACE, Boundary::Data).with_detail("font bytes contain no sfnt/TTC face")
            );
        }
        Self::from_db(db, origin, false).ok_or_else(|| {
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
        let mut source = Self::from_db(db, FaceOrigin::Embedded, false).ok_or_else(|| {
            Diag::fatal(code::font::BAD_FACE, Boundary::Data).with_detail("embedded fonts exposed no usable face")
        })?;
        if source.default_face_id.is_none() {
            source.default_face_id = source.catalog.first().map(|entry| entry.face);
        }
        Ok(source)
    }

    pub fn load_with_extra_bytes(extra: &[Arc<Vec<u8>>]) -> Result<Self, Diag> {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        for bytes in extra {
            db.load_font_source(fontdb::Source::Binary(bytes.clone()));
        }
        if db.is_empty() {
            return Err(Self::empty_source_error());
        }
        Self::from_db(db, FaceOrigin::System, false).ok_or_else(|| {
            Diag::fatal(code::font::BAD_FACE, Boundary::Data).with_detail("fontdb exposed no usable face")
        })
    }

    pub fn load_system_fonts() -> Result<Self, Diag> {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        if db.is_empty() {
            return Err(Self::empty_source_error());
        }
        Self::from_db(db, FaceOrigin::System, true).ok_or_else(|| {
            Diag::fatal(code::font::BAD_FACE, Boundary::Data).with_detail("fontdb exposed no usable face")
        })
    }

    fn from_db(db: fontdb::Database, default_origin: FaceOrigin, force_system_origin: bool) -> Option<Self> {
        if db.is_empty() {
            return None;
        }
        let mut faces = Vec::new();
        let mut by_db = HashMap::new();
        for info in db.faces() {
            let families: Vec<String> = info.families.iter().map(|(n, _)| n.clone()).collect();
            let family_key = families.first().map_or_else(String::new, |n| normalize_name(n));
            let origin = if force_system_origin {
                FaceOrigin::System
            } else if default_origin == FaceOrigin::Embedded {
                FaceOrigin::Embedded
            } else if matches!(info.source, fontdb::Source::File(_)) {
                FaceOrigin::System
            } else {
                FaceOrigin::Embedded
            };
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
                origin,
                source_path: source_path_of(&info.source),
                units_per_em: 0,
                ascender: 0,
            });
        }
        if faces.is_empty() {
            return None;
        }
        Some(
            Self {
                db,
                faces,
                by_db,
                origin: default_origin,
                catalog: Vec::new(),
                family_index: HashMap::new(),
                embedded_family_index: HashMap::new(),
                default_hit: None,
                default_face_id: None,
                data_cache: Mutex::new(HashMap::new()),
                bold_cache: Mutex::new(HashMap::new()),
                glyph_index_cache: Mutex::new(HashMap::new()),
            }
            .finish(),
        )
    }
}
