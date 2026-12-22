use crate::engine::Engine;
use crate::engine::EngineOptions;
use crate::engine::FontChoice;

impl Engine {
    pub fn warm_text(&mut self) {
        self.renderer.warm_text();
    }

    #[must_use]
    pub fn font_summary(&self) -> Option<&str> {
        self.renderer.font_summary()
    }

    #[must_use]
    pub fn glyph_cache_stats(&self) -> Option<yu_font::CacheStats> {
        self.renderer.glyph_cache_stats()
    }

    pub fn set_force_font(&mut self, family: Option<String>) {
        self.renderer.set_force_font(family);
    }

    pub fn set_default_font(&mut self, family: Option<String>) {
        self.renderer.set_default_font(family);
    }
}

pub const DEFAULT_HOST_FONT_FAMILY: &str = "OPPO Sans 4.0";

pub fn preferred_host_font_choice(font_bytes: &[std::sync::Arc<Vec<u8>>]) -> FontChoice {
    if font_bytes.is_empty() {
        return FontChoice::Script;
    }
    for (index, bytes) in font_bytes.iter().enumerate() {
        let matches = yu_font::families_from_bytes(bytes)
            .iter()
            .any(|family| same_font_family(family, DEFAULT_HOST_FONT_FAMILY));
        if matches {
            return FontChoice::HostFont(index);
        }
    }
    FontChoice::HostFont(0)
}

pub(crate) fn apply_default_font_script_aliases(vm: &mut yu_vm::Vm, opts: &EngineOptions) {
    let Some(family) = host_font_family(opts) else {
        return;
    };
    let mut aliases: Vec<&str> = yu_font::ENGINE_DEFAULT_FAMILIES.to_vec();
    aliases.extend(["MS Gothic", "MS PGothic", "MS Mincho", "MS PMincho"]);
    match vm.apply_default_font_aliases(&family, &aliases) {
        Ok(count) if count > 0 => {
            log::info!(
                target: "yu-font",
                "[font] script default-font name aliases mapped to \"{family}\" ({count} literals)"
            );
        }
        Ok(_) => {}
        Err(error) => {
            log::warn!(target: "yu-font", "[font] {error}; script default-font name aliases left unchanged");
        }
    }
}

pub(super) fn host_font_family(opts: &EngineOptions) -> Option<String> {
    match &opts.font {
        FontChoice::Script => None,
        FontChoice::Family(name) => Some(name.clone()),
        FontChoice::HostFont(index) => opts
            .font_bytes
            .get(*index)
            .and_then(|bytes| yu_font::families_from_bytes(bytes).into_iter().next()),
    }
}

pub(super) fn same_font_family(a: &str, b: &str) -> bool {
    yu_font::source::normalize_name(a) == yu_font::source::normalize_name(b)
}
