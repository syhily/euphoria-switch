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
        let host_face = host_name.as_deref().and_then(|name| {
            renderer
                .source()
                .find_family_prefer(name, yu_font::FaceOrigin::Embedded)
        });
        let host_bytes = host_name.as_deref().and_then(|name| {

            if host_face.is_none()
            {
                log::warn!(
                    target: "yu-font",
                    "[font] host default family \"{name}\" is not installed; \
                     it will not appear in the in-game font list"
                );
                return None;
            }
            match yu_format::Codec::Cp932
                .encode(name, b"fontlist")
                .ok()
                .filter(|bytes| !bytes.is_empty())
            {
                Some(bytes) => Some(bytes),
                None => {
                    log::warn!(
                        target: "yu-font",
                        "[font] host default family \"{name}\" cannot be encoded as                          CP932; it will not appear in the in-game font list"
                    );
                    None
                }
            }
        });
        let mut seen = std::collections::BTreeSet::new();
        let mut out = Vec::new();
        let mut faces = Vec::new();
        if self.host_fonts_only {
            for (face, name) in renderer.source().embedded_families() {
                let renamed = host_face == Some(face);
                let target_name = if renamed {
                    host_name.as_deref().unwrap_or(name)
                } else {
                    name
                };
                if let Ok(bytes) = yu_format::Codec::Cp932.encode(target_name, b"fontlist")
                    && !bytes.is_empty()
                    && seen.insert(bytes.clone())
                {
                    out.push(bytes);
                    faces.push(face);
                }
            }
            self.catalog_cache = Some(out.clone());
            self.catalog_faces = Some(faces);
            return out;
        }
        if let (Some(bytes), Some(face)) = (&host_bytes, host_face)
            && seen.insert(bytes.clone())
        {
            out.push(bytes.clone());
            faces.push(face);
        }
        for entry in renderer.source().catalog() {
            let renamed = host_bytes.is_some() && renderer.source().is_engine_default_family(&entry.name);
            let bytes = if renamed {
                host_bytes.clone().expect("checked above")
            } else {
                match yu_format::Codec::Cp932.encode(&entry.name, b"fontlist") {
                    Ok(bytes) => bytes,
                    Err(_) => continue,
                }
            };
            if !bytes.is_empty() && seen.insert(bytes.clone()) {
                out.push(bytes);
                faces.push(if renamed {
                    host_face.expect("host bytes imply face")
                } else {
                    entry.face
                });
            }
        }
        debug_assert_eq!(out.len(), faces.len());
        self.catalog_cache = Some(out.clone());
        self.catalog_faces = Some(faces);
        out
    }

    pub(crate) fn catalog_face_at(&mut self, no: usize) -> Option<yu_font::FaceId> {
        if self.host_fonts_only {
            let _ = self.catalog_cp932();
            return self.catalog_faces.as_ref()?.get(no).copied();
        }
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
            let Ok(bytes) = yu_format::Codec::Cp932.encode(&entry.name, b"fontlist") else {
                continue;
            };
            if !bytes.is_empty() && !out.contains(&bytes) {
                out.push(bytes);
            }
        }
        out
    }

    pub fn font_families(&mut self) -> Vec<Vec<u8>> {
        if self.host_fonts_only {
            return self.catalog_cp932();
        }
        if !self.ensure() {
            return Vec::new();
        }
        let renderer = self.renderer.as_ref().expect("ensured above");
        let mut seen = std::collections::BTreeSet::new();
        let mut out = Vec::new();
        for entry in renderer.source().catalog() {
            let Ok(bytes) = yu_format::Codec::Cp932.encode(&entry.name, b"fontlist") else {
                continue;
            };
            if seen.insert(bytes.clone()) {
                out.push(bytes);
            }
        }
        out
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
