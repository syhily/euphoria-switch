use crate::core::text::TextComposer;

impl TextComposer {
    pub fn catalog_cp932(&mut self) -> Vec<Vec<u8>> {
        if let Some(hit) = &self.catalog_cache {
            return hit.clone();
        }
        if !self.ensure() {
            return Vec::new();
        }
        let host_name = self.default_font.clone();
        let renderer = self.renderer.as_ref().expect("ensured above");
        let host_face = host_name
            .as_deref()
            .and_then(|name| renderer.source().find_family(name));
        if let Some(name) = host_name.as_deref()
            && host_face.is_none()
        {
            log::warn!(
                target: "yu-font",
                "[font] host default family \"{name}\" is not installed; it will not appear in the in-game font list"
            );
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut out = Vec::new();
        let mut faces = Vec::new();
        for (face, name) in renderer.source().embedded_families() {
            let target_name = if host_face == Some(face) {
                host_name.as_deref().unwrap_or(name)
            } else {
                name
            };
            if let Ok(bytes) = yu_format::codec::encode(target_name, b"fontlist")
                && !bytes.is_empty()
                && seen.insert(bytes.clone())
            {
                out.push(bytes);
                faces.push(face);
            }
        }
        debug_assert_eq!(out.len(), faces.len());
        self.catalog_cache = Some(out.clone());
        self.catalog_faces = Some(faces);
        out
    }

    pub(crate) fn catalog_face_at(&mut self, no: usize) -> Option<yu_font::FaceId> {
        if self.catalog_faces.is_none() {
            let _ = self.catalog_cp932();
        }
        self.catalog_faces.as_ref()?.get(no).copied()
    }

    pub fn engine_default_names_cp932(&mut self) -> Vec<Vec<u8>> {
        if !self.ensure() {
            return Vec::new();
        }
        let renderer = self.renderer.as_ref().expect("ensured above");
        let source = renderer.source();
        let mut out = Vec::new();
        for entry in source.catalog() {
            if !source.is_engine_default_family(&entry.name) {
                continue;
            }
            let Ok(bytes) = yu_format::codec::encode(&entry.name, b"fontlist") else {
                continue;
            };
            if !bytes.is_empty() && !out.contains(&bytes) {
                out.push(bytes);
            }
        }
        out
    }

    pub fn font_families(&mut self) -> Vec<Vec<u8>> {
        self.catalog_cp932()
    }

    pub fn add_font_bytes(&mut self, bytes: &[std::sync::Arc<Vec<u8>>]) {
        let mut added = false;
        for item in bytes {
            if !self
                .host_font_bytes
                .iter()
                .any(|existing| std::sync::Arc::ptr_eq(existing, item))
            {
                self.host_font_bytes.push(std::sync::Arc::clone(item));
                added = true;
            }
        }
        if added {
            self.rebuild_source();
        }
    }
}
