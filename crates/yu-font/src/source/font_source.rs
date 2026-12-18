mod font_source_group;
pub use font_source_group::FontSource;
mod finish;
mod from;
mod load;
mod resolve;

use super::*;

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
    pub fn with_face_data<T>(
        &self,
        face: FaceId,
        f: impl FnOnce(&[u8], u32) -> T,
    ) -> Result<T, Diag> {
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
}
