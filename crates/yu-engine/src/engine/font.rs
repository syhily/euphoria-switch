use crate::CliResult;
use crate::Failure;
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

pub fn apply_patch_font(opts: &mut EngineOptions, font: &crate::patch::PatchFont) -> CliResult<()> {
    let bytes = font.load()?;
    let family = yu_font::families_from_bytes(&bytes).into_iter().next().ok_or_else(|| {
        Failure::runtime(format!(
            "patch font {} has no usable family (fontdb did not recognize it)",
            font.path.display()
        ))
    })?;
    if !font.force {
        if !font_bytes_has_family(opts, &family) {
            opts.font_bytes.push(std::sync::Arc::new(bytes));
        }
        log::info!(
            target: "yu-font",
            "[patch] patch font {} -> family \"{family}\"; added to the font list only (not forced)",
            font.path.display()
        );
        return Ok(());
    }
    match host_font_family(opts) {
        None => {
            let index = opts.font_bytes.len();
            opts.font_bytes.push(std::sync::Arc::new(bytes));
            opts.font = FontChoice::HostFont(index);
            opts.font_lock = true;
            log::info!(
                target: "yu-font",
                "[patch] patch font {} -> family \"{family}\"; FONTCHANGER-style, forcing all FONT requests",
                font.path.display()
            );
        }
        Some(chosen) if same_font_family(&chosen, &family) => {
            if !font_bytes_has_family(opts, &family) {
                opts.font_bytes.push(std::sync::Arc::new(bytes));
            }
            opts.font_lock = true;
            log::info!(
                target: "yu-font",
                "[patch] host font \"{chosen}\" is the patch font \"{family}\"; promoted to forcing all FONT requests"
            );
        }
        Some(chosen) if opts.font_lock => {
            log::warn!(
                target: "yu-font",
                "[patch] detected patch font \"{family}\" ({}), but the host `--font-lock` pinned \
                 \"{chosen}\"; keeping the host-forced font (carrier glyphs may render wrong)",
                font.path.display()
            );
        }
        Some(chosen) => {
            let index = opts.font_bytes.len();
            opts.font_bytes.push(std::sync::Arc::new(bytes));
            opts.font = FontChoice::HostFont(index);
            opts.font_lock = true;
            log::warn!(
                target: "yu-font",
                "[patch] host font \"{chosen}\" is not locked; taken over by the patch font \"{family}\" \
                 ({}); to keep the host font, add `--font-lock`/an explicit lock",
                font.path.display()
            );
        }
    }
    Ok(())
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

pub(super) fn font_bytes_has_family(opts: &EngineOptions, family: &str) -> bool {
    opts.font_bytes.iter().any(|bytes| {
        yu_font::families_from_bytes(bytes)
            .iter()
            .any(|candidate| same_font_family(candidate, family))
    })
}
