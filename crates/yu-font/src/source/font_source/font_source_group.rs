use super::*;

impl FontSource {
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn empty_source_error() -> Diag {
        Diag::fatal(code::font::SYSTEM_UNAVAILABLE, Boundary::Platform)
            .with_detail("no host-supplied font bytes on wasm32")
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn empty_source_error() -> Diag {
        Diag::fatal(code::font::MISSING, Boundary::Platform)
            .with_detail("system font enumeration returned zero faces")
    }

    #[must_use]
    pub fn origin(&self) -> FaceOrigin {
        self.origin
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.faces.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    #[must_use]
    pub fn describe_face(&self, face: FaceId) -> String {
        let Ok(info) = self.face_info(face) else {
            return format!("<unknown face {}>", face.index());
        };
        let families = info.families.join(" / ");
        let file = match &info.source_path {
            Some(path) => path.display().to_string(),
            None => "<caller-supplied bytes>".to_string(),
        };
        format!(
            "family=\"{families}\" postscript=\"{}\" weight={} style={:?} ttc_index={} origin={:?} file=\"{file}\"",
            info.post_script_name, info.weight, info.style, info.index, info.origin
        )
    }

    #[must_use]
    pub fn default_family_hit(&self) -> Option<&'static str> {
        self.default_hit
    }

    #[must_use]
    pub fn fullwidth_is_monospace(&self, face: FaceId) -> bool {
        const SAMPLE: [char; 8] = ['あ', 'ア', '機', '４', 'Ｅ', '－', 'ｍ', 'ッ'];
        let mut first: Option<f32> = None;
        for ch in SAMPLE {
            let Ok(Some(gid)) = self.glyph_index(face, ch) else {
                return false;
            };
            let Ok(px) = self.advance_px(face, gid, 100, 100) else {
                return false;
            };
            match first {
                None => first = Some(px),

                Some(v) if (v - px).abs() > 0.5 => return false,
                _ => {}
            }
        }
        first.is_some()
    }

    #[must_use]
    pub fn catalog(&self) -> &[FamilyEntry] {
        &self.catalog
    }

    #[must_use]
    pub fn family_names(&self) -> Vec<String> {
        self.catalog.iter().map(|e| e.name.clone()).collect()
    }

    #[must_use]
    pub fn find_family(&self, name: &str) -> Option<FaceId> {
        let want = normalize_name(name);
        self.family_index.get(&want).map(|(face, _)| *face)
    }

    #[must_use]
    pub fn find_family_prefer(&self, name: &str, prefer: FaceOrigin) -> Option<FaceId> {
        let want = normalize_name(name);
        match prefer {
            FaceOrigin::Embedded => self
                .embedded_family_index
                .get(&want)
                .or_else(|| self.family_index.get(&want))
                .map(|(face, _)| *face),
            FaceOrigin::System => self.family_index.get(&want).map(|(face, _)| *face),
        }
    }

    #[must_use]
    pub fn is_engine_default_family(&self, name: &str) -> bool {
        let Some(face) = self.find_family(name) else {
            return false;
        };
        let key = &self.faces[face.0 as usize].family_key;
        ENGINE_DEFAULT_FAMILIES
            .iter()
            .filter_map(|candidate| self.find_family(candidate))
            .any(|engine| &self.faces[engine.0 as usize].family_key == key)
    }

    pub fn default_face(&self) -> Result<FaceId, Diag> {
        self.default_face_id.ok_or_else(|| {
            Diag::fatal(code::font::MISSING, Boundary::Platform).with_detail(format!(
                "none of the engine default families is installed: {}",
                ENGINE_DEFAULT_FAMILIES.join(", ")
            ))
        })
    }

    #[must_use]
    pub fn family_has_bold(&self, face: FaceId) -> bool {
        let Ok(base) = self.record(face) else {
            return false;
        };
        self.faces.iter().any(|f| {
            f.family_key == base.family_key
                && (f.weight >= 550
                    || self
                        .by_db
                        .get(&f.db_id)
                        .is_some_and(|&fid| self.face_declared_bold(fid)))
        })
    }

    pub(crate) fn shared_face_data(&self, face: FaceId) -> Result<(SharedFaceData, u32), Diag> {
        let r = self.record(face)?;
        if let Some(path) = &r.source_path {
            let cached = self
                .data_cache
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(path)
                .cloned();
            let bytes = match cached {
                Some(bytes) => bytes,
                None => {
                    let bytes = Arc::new(std::fs::read(path).map_err(|e| {
                        Diag::fatal(code::font::IO, Boundary::Platform)
                            .with_detail(format!("cannot read font {}: {e}", path.display()))
                    })?);
                    self.data_cache
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(path.clone(), Arc::clone(&bytes));
                    bytes
                }
            };
            return Ok((bytes, r.index));
        }
        match self.db.face_source(r.db_id) {
            Some((fontdb::Source::Binary(bytes), index)) => Ok((bytes, index)),
            _ => Err(Diag::fatal(code::font::BAD_FACE, Boundary::Data)
                .with_detail("fontdb could not expose face bytes")),
        }
    }

    pub fn glyph_index(&self, face: FaceId, ch: char) -> Result<Option<u16>, Diag> {
        self.with_face_data(face, |bytes, index| {
            let font = ttf_parser::Face::parse(bytes, index).ok()?;
            if ch == '\0' {
                Some(0)
            } else {
                font.glyph_index(ch).map(|gid| gid.0)
            }
        })
    }

    pub fn advance_px(&self, face: FaceId, gid: u16, sx: u16, sy: u16) -> Result<f32, Diag> {
        if sy == 0 {
            return Ok(0.0);
        }
        self.with_face_data(face, |bytes, index| {
            let Ok(font) = ttf_parser::Face::parse(bytes, index) else {
                return 0.0;
            };
            let units_per_em = f32::from(font.units_per_em());
            if units_per_em == 0.0 {
                return 0.0;
            }
            font.glyph_hor_advance(ttf_parser::GlyphId(gid))
                .map_or(0.0, |advance| {
                    f32::from(advance) * f32::from(sx) / units_per_em
                })
        })
    }

    pub fn units_per_em(&self, face: FaceId) -> Result<u16, Diag> {
        self.with_face_data(face, |bytes, index| {
            ttf_parser::Face::parse(bytes, index)
                .map(|font| font.units_per_em())
                .unwrap_or(0)
        })
    }

    pub fn ascent_px(&self, face: FaceId, sy: u16) -> Result<f32, Diag> {
        if sy == 0 {
            return Ok(0.0);
        }
        self.with_face_data(face, |bytes, index| {
            ttf_parser::Face::parse(bytes, index)
                .map(|font| {
                    let units_per_em = font.units_per_em();
                    if units_per_em == 0 {
                        0.0
                    } else {
                        f32::from(font.ascender()) * f32::from(sy) / f32::from(units_per_em)
                    }
                })
                .unwrap_or(0.0)
        })
    }

    pub fn kerning_units(&self, face: FaceId, left: u16, right: u16) -> Result<i16, Diag> {
        self.with_face_data(face, |bytes, index| {
            let Ok(font) = ttf_parser::Face::parse(bytes, index) else {
                return 0;
            };
            let Some(table) = font.raw_face().table(ttf_parser::Tag::from_bytes(b"kern")) else {
                return 0;
            };
            parse_kern_format0(table, left, right).unwrap_or(0)
        })
    }

    pub(crate) fn record(&self, face: FaceId) -> Result<&FaceRecord, Diag> {
        self.faces.get(face.0 as usize).ok_or_else(|| {
            Diag::fatal(code::font::MISSING, Boundary::Data)
                .with_detail(format!("face index {} is not in this source", face.0))
        })
    }
}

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
