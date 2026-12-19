use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::face::FaceId;
use crate::face::FaceStyle;
use crate::face::ResolvedFace;
use crate::source::FaceRecord;
use crate::source::FontSource;
use crate::style::Italic;
impl FontSource {
    pub fn resolve_style(&self, face: FaceId, bold: bool, italic: Italic) -> Result<ResolvedFace, Diag> {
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
        let index = self.faces.iter().position(|f| f.db_id == rec.db_id).ok_or_else(|| {
            Diag::fatal(code::font::BAD_FACE, Boundary::Data)
                .with_detail("resolved face is missing from the source table")
        })?;
        Ok(ResolvedFace {
            face: FaceId(index as u32),
            synthetic_bold,
            synthetic_italic,
        })
    }
}
