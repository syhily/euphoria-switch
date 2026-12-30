use yu_diag::Diag;

use crate::face::FaceId;
use crate::face::FaceStyle;
use crate::face::ResolvedFace;
use crate::source::FaceRecord;
use crate::source::FontSource;
use crate::style::Italic;

impl FontSource {
    pub(crate) fn resolve_style(&self, face: FaceId, bold: bool, italic: Italic) -> Result<ResolvedFace, Diag> {
        let base = face.0 as usize;
        self.record(face)?;
        let want_style = if matches!(italic, Italic::Face) {
            fontdb::Style::Italic
        } else {
            fontdb::Style::Normal
        };
        let want_weight = if bold { 700 } else { 400 };
        let mut chosen = None;
        'outer: for family in &self.faces[base].families {
            let query = fontdb::Query {
                families: &[fontdb::Family::Name(family)],
                weight: fontdb::Weight(want_weight),
                stretch: fontdb::Stretch::Normal,
                style: want_style,
            };
            if let Some(id) = self.db.query(&query)
                && let Some(&fid) = self.by_db.get(&id)
            {
                let rec = &self.faces[fid.0 as usize];
                if rec.family_key == self.faces[base].family_key {
                    chosen = Some(fid.0 as usize);
                    break 'outer;
                }
            }
        }
        let index = chosen.unwrap_or(base);
        let rec: &FaceRecord = &self.faces[index];

        let face_declared = self.face_declared_bold(FaceId(index as u32));
        let synthetic_bold = bold && rec.weight < 550 && !face_declared;
        let synthetic_italic = match italic {
            Italic::None => false,
            Italic::Synthetic { .. } => true,
            Italic::Face => rec.style == FaceStyle::Normal,
        };
        Ok(ResolvedFace {
            face: FaceId(index as u32),
            synthetic_bold,
            synthetic_italic,
        })
    }
}
