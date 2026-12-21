use std::collections::HashMap;

use crate::face::FaceId;
use crate::face::FaceOrigin;
use crate::face::FaceStyle;
use crate::face::FamilyEntry;
use crate::source::ENGINE_DEFAULT_FAMILIES;
use crate::source::FontSource;
use crate::source::normalize_name;

type FamilyScore = (u8, u8, u32);
type CatalogScore = (u8, u8, u8, u32);
impl FontSource {
    pub(crate) fn finish(mut self) -> Self {
        let mut best_by_name: HashMap<String, (FaceId, CatalogScore)> = HashMap::new();
        let mut family_index: HashMap<String, (FaceId, FamilyScore)> = HashMap::new();
        let mut embedded_family_index: HashMap<String, (FaceId, FamilyScore)> = HashMap::new();
        for (idx, f) in self.faces.iter().enumerate() {
            let id = FaceId(idx as u32);
            let score = (
                (f.style == FaceStyle::Normal) as u8,
                (f.weight == 400) as u8,
                u32::MAX - idx as u32,
            );

            let catalog_score = ((f.origin == FaceOrigin::Embedded) as u8, score.0, score.1, score.2);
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
        self.default_face_id = self
            .default_hit
            .and_then(|name| family_index.get(&normalize_name(name)).map(|(face, _)| *face))
            .or_else(|| {
                self.catalog
                    .iter()
                    .find(|entry| entry.origin == FaceOrigin::Embedded)
                    .or_else(|| self.catalog.first())
                    .map(|entry| entry.face)
            });
        self.family_index = family_index;
        self.embedded_family_index = embedded_family_index;
        self
    }
}
