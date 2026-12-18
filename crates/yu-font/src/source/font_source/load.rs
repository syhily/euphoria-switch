use super::*;

impl FontSource {
    pub fn load_with_extra_bytes(extra: &[Vec<u8>]) -> Result<Self, Diag> {
        let mut db = fontdb::Database::new();
        #[cfg(not(target_arch = "wasm32"))]
        {
            db.load_system_fonts();
            #[cfg(target_os = "android")]
            for dir in ANDROID_FONT_DIRS {
                if std::path::Path::new(dir).is_dir() {
                    db.load_fonts_dir(dir);
                }
            }
        }
        for bytes in extra {
            db.load_font_data(bytes.clone());
        }
        if db.is_empty() {
            return Err(Self::empty_source_error());
        }
        let mut faces = Vec::new();
        let mut by_db = HashMap::new();
        for info in db.faces() {
            let families: Vec<String> = info.families.iter().map(|(n, _)| n.clone()).collect();
            let family_key = families
                .first()
                .map(|n| normalize_name(n))
                .unwrap_or_default();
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

                #[cfg(not(target_arch = "wasm32"))]
                origin: if matches!(info.source, fontdb::Source::File(_)) {
                    FaceOrigin::System
                } else {
                    FaceOrigin::Embedded
                },
                #[cfg(target_arch = "wasm32")]
                origin: FaceOrigin::Embedded,
                source_path: source_path_of(&info.source),
            });
        }
        if faces.is_empty() {
            return Err(Diag::fatal(code::font::BAD_FACE, Boundary::Data)
                .with_detail("fontdb exposed no usable face"));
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

    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_system_fonts() -> Result<Self, Diag> {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        #[cfg(target_os = "android")]
        for dir in ANDROID_FONT_DIRS {
            if std::path::Path::new(dir).is_dir() {
                db.load_fonts_dir(dir);
            }
        }
        if db.is_empty() {
            return Err(Diag::fatal(code::font::MISSING, Boundary::Platform)
                .with_detail("system font enumeration returned zero faces"));
        }
        let mut faces = Vec::new();
        let mut by_db = HashMap::new();
        for info in db.faces() {
            let families: Vec<String> = info.families.iter().map(|(n, _)| n.clone()).collect();
            let family_key = families
                .first()
                .map(|n| normalize_name(n))
                .unwrap_or_default();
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

    #[cfg(target_arch = "wasm32")]
    pub fn load_system_fonts() -> Result<Self, Diag> {
        Err(
            Diag::fatal(code::font::SYSTEM_UNAVAILABLE, Boundary::Platform)
                .with_detail("system font enumeration is unavailable on wasm32; supply font bytes"),
        )
    }
}
