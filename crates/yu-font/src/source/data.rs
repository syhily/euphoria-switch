use std::sync::Arc;
use std::sync::PoisonError;

use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::face::FaceId;
use crate::face::FaceInfo;
use crate::source::FontSource;
use crate::source::SharedFaceData;

impl FontSource {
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
    pub fn face_by_no(&self, no: usize) -> Option<FaceId> {
        self.catalog.get(no).map(|e| e.face)
    }
    pub(super) fn face_declared_bold(&self, face: FaceId) -> bool {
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
    pub fn with_face_data<T>(&self, face: FaceId, f: impl FnOnce(&[u8], u32) -> T) -> Result<T, Diag> {
        let (bytes, index) = self.shared_face_data(face)?;
        Ok(f(bytes.as_ref().as_ref(), index))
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
            _ => {
                Err(Diag::fatal(code::font::BAD_FACE, Boundary::Data).with_detail("fontdb could not expose face bytes"))
            }
        }
    }
}
