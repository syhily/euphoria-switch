use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use yu_log::{Boundary, Diag};

use crate::code;
use crate::style::Italic;

fn source_path_of(source: &fontdb::Source) -> Option<PathBuf> {
    let _ = source;
    #[cfg(not(target_arch = "wasm32"))]
    {
        match source {
            fontdb::Source::File(path) => return Some(path.clone()),
            _ => {}
        }
    }
    None
}

pub const ENGINE_DEFAULT_FAMILIES: &[&str] = &[
    "ＭＳ ゴシック",
    "標準ゴシック",
    "ＭＳ Ｐゴシック",
    "ＭＳ 明朝",
    "標準明朝",
];

#[cfg(target_os = "android")]
pub const ANDROID_FONT_DIRS: &[&str] = &["/system/fonts", "/product/fonts"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FaceOrigin {
   
    Embedded,
   
    System,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FamilyEntry {
    pub name: String,
    pub face: FaceId,
    pub origin: FaceOrigin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FaceStyle {
    Normal,
    Italic,
    Oblique,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FaceId(pub(crate) u32);

impl FaceId {
    #[cfg(test)]
    pub(crate) const fn synthetic_for_tests(id: u32) -> Self {
        Self(id)
    }

    #[must_use]
    pub const fn index(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FaceInfo {
    pub id: FaceId,
   
    pub families: Vec<String>,
    pub post_script_name: String,
    pub weight: u16,
    pub style: FaceStyle,
   
    pub index: u32,
    pub origin: FaceOrigin,
   
   
    pub source_path: Option<PathBuf>,
}

#[derive(Clone, Debug)]
struct FaceRecord {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedFace {
    pub face: FaceId,
   
    pub synthetic_bold: bool,
   
    pub synthetic_italic: bool,
}

pub(crate) type SharedFaceData = Arc<dyn AsRef<[u8]> + Sync + Send>;

pub struct FontSource {
    db: fontdb::Database,
    faces: Vec<FaceRecord>,
    by_db: HashMap<fontdb::ID, FaceId>,
    origin: FaceOrigin,
   
   
    catalog: Vec<FamilyEntry>,
   
   
    family_index: HashMap<String, (FaceId, (u8, u8, u32))>,
   
    embedded_family_index: HashMap<String, (FaceId, (u8, u8, u32))>,
   
    default_hit: Option<&'static str>,
    default_face_id: Option<FaceId>,
   
   
   
   
   
   
    data_cache: Mutex<HashMap<PathBuf, Arc<Vec<u8>>>>,
   
   
   
    bold_cache: Mutex<HashMap<FaceId, bool>>,
}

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

impl FontSource {
   
   
   
   
   
   
   
    fn finish(mut self) -> Self {
        let mut best_by_name: HashMap<String, (FaceId, (u8, u8, u8, u32))> = HashMap::new();
        let mut family_index: HashMap<String, (FaceId, (u8, u8, u32))> = HashMap::new();
        let mut embedded_family_index: HashMap<String, (FaceId, (u8, u8, u32))> = HashMap::new();
        for (idx, f) in self.faces.iter().enumerate() {
            let id = FaceId(idx as u32);
            let score = (
                (f.style == FaceStyle::Normal) as u8,
                (f.weight == 400) as u8,
                u32::MAX - idx as u32,
            );
           
           
            let catalog_score = (
                (f.origin == FaceOrigin::Embedded) as u8,
                score.0,
                score.1,
                score.2,
            );
            let primary = f
                .families
                .first()
                .cloned()
                .unwrap_or_else(|| f.post_script_name.clone());
            match best_by_name.get(&primary) {
                Some(&(_, seen)) if seen >= catalog_score => {}
                _ => {
                    best_by_name.insert(primary.clone(), (id, catalog_score));
                }
            }
            let mut aliases = Vec::with_capacity(f.families.len() + 2);
            aliases.push(f.family_key.as_str());
            for family in &f.families {
                aliases.push(family);
            }
            aliases.push(f.post_script_name.as_str());
            for alias in aliases {
                let key = normalize_name(alias);
                if key.is_empty() {
                    continue;
                }
                match family_index.get(&key) {
                    Some(&(_, seen)) if seen >= score => {}
                    _ => {
                        family_index.insert(key.clone(), (id, score));
                    }
                }
                if f.origin == FaceOrigin::Embedded {
                    match embedded_family_index.get(&key) {
                        Some(&(_, seen)) if seen >= score => {}
                        _ => {
                            embedded_family_index.insert(key, (id, score));
                        }
                    }
                }
            }
        }
        self.catalog = best_by_name
            .into_iter()
            .map(|(name, (face, _))| FamilyEntry {
                origin: self.faces[face.0 as usize].origin,
                name,
                face,
            })
            .collect();
        self.catalog.sort_by(|a, b| a.name.cmp(&b.name));
        self.default_hit = ENGINE_DEFAULT_FAMILIES
            .iter()
            .copied()
            .find(|name| family_index.contains_key(&normalize_name(name)));
        self.default_face_id = self.default_hit.and_then(|name| {
            family_index
                .get(&normalize_name(name))
                .map(|(face, _)| *face)
        });
        self.family_index = family_index;
        self.embedded_family_index = embedded_family_index;
        self
    }

   
   
    pub fn from_bytes(bytes: Vec<u8>, origin: FaceOrigin) -> Result<Self, Diag> {
        let mut db = fontdb::Database::new();
        let before = db.len();
        db.load_font_data(bytes);
        if db.len() == before {
            return Err(Diag::fatal(code::font::BAD_FACE, Boundary::Data)
                .with_detail("font bytes contain no sfnt/TTC face"));
        }
        let ids: Vec<fontdb::ID> = db.faces().map(|f| f.id).collect();
        let mut faces = Vec::new();
        let mut by_db = HashMap::new();
        for id in ids {
            let Some(info) = db.face(id) else { continue };
            let families: Vec<String> = info.families.iter().map(|(n, _)| n.clone()).collect();
            let family_key = families
                .first()
                .map(|n| normalize_name(n))
                .unwrap_or_default();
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
            return Err(Diag::fatal(code::font::BAD_FACE, Boundary::Data)
                .with_detail("fontdb exposed no usable face"));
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

   
    #[cfg(not(target_arch = "wasm32"))]
    pub fn from_file(path: impl AsRef<std::path::Path>) -> Result<Self, Diag> {
        let path = path.as_ref();
        let bytes = std::fs::read(path).map_err(|e| {
            Diag::fatal(code::font::IO, Boundary::Platform)
                .with_detail(format!("cannot read font {}: {e}", path.display()))
        })?;
        Self::from_bytes(bytes, FaceOrigin::Embedded)
    }

   
   
   
   
   
   
   
   
   
   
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

    #[cfg(target_arch = "wasm32")]
    fn empty_source_error() -> Diag {
        Diag::fatal(code::font::SYSTEM_UNAVAILABLE, Boundary::Platform)
            .with_detail("no host-supplied font bytes on wasm32")
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn empty_source_error() -> Diag {
        Diag::fatal(code::font::MISSING, Boundary::Platform)
            .with_detail("system font enumeration returned zero faces")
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

   
    pub fn face_info(&self, face: FaceId) -> Result<FaceInfo, Diag> {
        let r = self.record(face)?;
        Ok(FaceInfo {
            id: face,
            families: r.families.clone(),
            post_script_name: r.post_script_name.clone(),
            weight: r.weight,
            style: r.style,
            index: r.index,
            origin: r.origin,
            source_path: r.source_path.clone(),
        })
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
        self.default_face_id
            .ok_or_else(|| {
                Diag::fatal(code::font::MISSING, Boundary::Platform).with_detail(format!(
                    "none of the engine default families is installed: {}",
                    ENGINE_DEFAULT_FAMILIES.join(", ")
                ))
            })
    }

   
   
   
   
   
   
   
   
    #[must_use]
    pub fn face_by_no(&self, no: usize) -> Option<FaceId> {
        self.catalog.get(no).map(|e| e.face)
    }

   
   
   
   
    fn face_declared_bold(&self, face: FaceId) -> bool {
        if let Some(&hit) = self
            .bold_cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&face)
        {
            return hit;
        }
        let declared = self
            .with_face_data(face, |bytes, index| {
                ttf_parser::Face::parse(bytes, index)
                    .map(|f| f.is_bold())
                    .unwrap_or(false)
            })
            .unwrap_or(false);
        self.bold_cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(face, declared);
        declared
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

   
    pub fn resolve_style(
        &self,
        face: FaceId,
        bold: bool,
        italic: Italic,
    ) -> Result<ResolvedFace, Diag> {
        let base = self.record(face)?;
        let want_italic = matches!(italic, Italic::Face);
        let want_style = if want_italic {
            fontdb::Style::Italic
        } else {
            fontdb::Style::Normal
        };
        let want_weight = if bold { 700 } else { 400 };
        let mut chosen: Option<&FaceRecord> = None;
        'outer: for family in &base.families {
            let query = fontdb::Query {
                families: &[fontdb::Family::Name(family)],
                weight: fontdb::Weight(want_weight),
                stretch: fontdb::Stretch::Normal,
                style: want_style,
            };
            if let Some(id) = self.db.query(&query) {
                if let Some(&fid) = self.by_db.get(&id) {
                    let rec = &self.faces[fid.0 as usize];
                    if rec.family_key == base.family_key {
                        chosen = Some(rec);
                        break 'outer;
                    }
                }
            }
        }
        let rec = chosen.unwrap_or(base);
       
       
        let face_declared = self
            .by_db
            .get(&rec.db_id)
            .is_some_and(|&fid| self.face_declared_bold(fid));
        let synthetic_bold = bold && rec.weight < 550 && !face_declared;
        let synthetic_italic = match italic {
            Italic::None => false,
            Italic::Synthetic { .. } => true,
            Italic::Face => rec.style == FaceStyle::Normal,
        };
        let index = self
            .faces
            .iter()
            .position(|f| f.db_id == rec.db_id)
            .ok_or_else(|| {
                Diag::fatal(code::font::BAD_FACE, Boundary::Data)
                    .with_detail("resolved face is missing from the source table")
            })?;
        Ok(ResolvedFace {
            face: FaceId(index as u32),
            synthetic_bold,
            synthetic_italic,
        })
    }

   
   
   
   
   
    pub fn with_face_data<T>(
        &self,
        face: FaceId,
        f: impl FnOnce(&[u8], u32) -> T,
    ) -> Result<T, Diag> {
        let (bytes, index) = self.shared_face_data(face)?;
        Ok(f(bytes.as_ref().as_ref(), index))
    }

    pub(crate) fn shared_face_data(
        &self,
        face: FaceId,
    ) -> Result<(SharedFaceData, u32), Diag> {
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
                        Diag::fatal(code::font::IO, Boundary::Platform).with_detail(format!(
                            "cannot read font {}: {e}",
                            path.display()
                        ))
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

   
   
   
   
   
   
   
   
   
   
    #[must_use]
    pub fn face_has_char(&self, face: FaceId, ch: char) -> bool {
        let Ok(record) = self.record(face) else {
            return false;
        };
        if let Some(path) = &record.source_path {
            let Ok(bytes) = std::fs::read(path) else {
                return false;
            };
            let Ok(font) = ttf_parser::Face::parse(&bytes, record.index) else {
                return false;
            };
            return ch == '\0' || font.glyph_index(ch).is_some();
        }
        matches!(self.glyph_index(face, ch), Ok(Some(gid)) if gid != 0)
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

    fn record(&self, face: FaceId) -> Result<&FaceRecord, Diag> {
        self.faces.get(face.0 as usize).ok_or_else(|| {
            Diag::fatal(code::font::MISSING, Boundary::Data)
                .with_detail(format!("face index {} is not in this source", face.0))
        })
    }
}

fn parse_kern_format0(table: &[u8], left: u16, right: u16) -> Option<i16> {
    let u16_at = |at: usize| -> Option<u16> {
        table
            .get(at..at + 2)
            .map(|b| u16::from_be_bytes([b[0], b[1]]))
    };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_font_name_folds_fullwidth_ascii() {
       
       
        assert_eq!(
            normalize_name("ＭＳ ゴシック"),
            normalize_name("ＭＳ　ゴシック")
        );
        assert_eq!(normalize_name("ＭＳ Ｐゴシック"), "mspゴシック");
        assert_ne!(normalize_name("ＭＳ 明朝"), normalize_name("ＭＳ ゴシック"));
    }

    #[test]
    fn kern_format0_parser_reads_a_pair() {
       
        let mut t = Vec::new();
        t.extend_from_slice(&0u16.to_be_bytes());

        t.extend_from_slice(&1u16.to_be_bytes());

        t.extend_from_slice(&0u16.to_be_bytes());

        t.extend_from_slice(&20u16.to_be_bytes());

        t.extend_from_slice(&0x0001u16.to_be_bytes());

        t.extend_from_slice(&1u16.to_be_bytes());

        t.extend_from_slice(&0u16.to_be_bytes());

        t.extend_from_slice(&0u16.to_be_bytes());

        t.extend_from_slice(&0u16.to_be_bytes());

        t.extend_from_slice(&1u16.to_be_bytes());

        t.extend_from_slice(&2u16.to_be_bytes());

        t.extend_from_slice(&(-50i16).to_be_bytes());

        assert_eq!(parse_kern_format0(&t, 1, 2), Some(-50));
        assert_eq!(parse_kern_format0(&t, 1, 3), None);
    }

    #[test]
    fn bad_font_bytes_are_a_diag_not_a_panic() {
        let err = FontSource::from_bytes(vec![0u8; 32], FaceOrigin::Embedded).unwrap_err();
        assert_eq!(err.code, code::font::BAD_FACE);
    }
}
