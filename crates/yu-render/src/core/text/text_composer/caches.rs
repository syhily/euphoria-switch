use super::*;

impl TextComposer {
    pub fn clear_text_caches(&mut self) {
        self.compose_cache.clear();
        self.base_cache.clear();
        self.cache_bytes = 0;
        self.base_cache_bytes = 0;
    }

    pub(crate) fn invalidate_font_caches(&mut self, catalog: bool) {
        self.faces.clear();
        self.ascent_cache.clear();
        self.compose_cache.clear();
        self.base_cache.clear();
        self.cache_bytes = 0;
        self.base_cache_bytes = 0;
        if catalog {
            self.catalog_cache = None;
            self.catalog_faces = None;
        }
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.clear_cache();
        }
    }
}
