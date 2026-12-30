use std::collections::HashMap;

use crate::face::FaceId;
use crate::face::FaceStyle;
use crate::face::FamilyEntry;
use crate::source::ENGINE_DEFAULT_FAMILIES;
use crate::source::FontSource;
use crate::source::normalize_name;

type FamilyScore = (u8, u8, u32);
type CatalogScore = (u8, u8, u32);
impl FontSource {
    pub(crate) fn rebuild_indexes(&mut self) {
        let mut best_by_name: HashMap<String, (FaceId, CatalogScore)> = HashMap::new();
        let mut family_index: HashMap<String, (FaceId, FamilyScore)> = HashMap::new();
        for (idx, f) in self.faces.iter().enumerate() {
            let id = FaceId(idx as u32);
            let score = (
                (f.style == FaceStyle::Normal) as u8,
                (f.weight == 400) as u8,
                u32::MAX - idx as u32,
            );

            let catalog_score = (score.0, score.1, score.2);
            let primary = f
                .families
                .first()
                .cloned()
                .unwrap_or_else(|| f.post_script_name.clone());
            match best_by_name.get(&primary) {
                Some(&(_, seen)) if seen >= catalog_score => {}
                _ => {
                    best_by_name.insert(primary, (id, catalog_score));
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
                        family_index.insert(key, (id, score));
                    }
                }
            }
        }
        self.catalog = best_by_name
            .into_iter()
            .map(|(name, (face, _))| FamilyEntry { name, face })
            .collect();
        self.catalog.sort_by(|a, b| a.name.cmp(&b.name));
        self.default_hit = ENGINE_DEFAULT_FAMILIES
            .iter()
            .copied()
            .find(|name| family_index.contains_key(&normalize_name(name)));
        self.default_face_id = self
            .default_hit
            .and_then(|name| family_index.get(&normalize_name(name)).map(|(face, _)| *face));
        self.family_index = family_index;
    }
}
