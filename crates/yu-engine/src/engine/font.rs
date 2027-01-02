use crate::CliResult;
use crate::Failure;
use crate::engine::Engine;
use crate::engine::EngineOptions;
use crate::engine::FontChoice;

impl Engine {
    pub fn set_default_font(&mut self, family: Option<String>) {
        self.text.text_composer.borrow_mut().set_default_font(family.clone());
        self.render.renderer.set_default_font(family);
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
    FontChoice::Family(DEFAULT_HOST_FONT_FAMILY.to_string())
}

pub(crate) fn apply_default_font_script_aliases(vm: &mut yu_vm::Vm, opts: &EngineOptions) {
    let Ok(Some(family)) = default_font_family(opts) else {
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

pub(crate) fn default_font_family(opts: &EngineOptions) -> CliResult<Option<String>> {
    let family = match &opts.font {
        FontChoice::Script => return Ok(None),
        FontChoice::Family(name) => name.clone(),
        FontChoice::HostFont(index) => {
            let bytes = opts.font_bytes.get(*index).ok_or_else(|| {
                Failure::runtime(format!(
                    "FontChoice::HostFont({index}) out of range: font_bytes has {} entries",
                    opts.font_bytes.len()
                ))
            })?;
            yu_font::families_from_bytes(bytes).into_iter().next().ok_or_else(|| {
                Failure::runtime(format!(
                    "font_bytes[{index}] has no usable family (fontdb did not recognize it)"
                ))
            })?
        }
    };
    Ok(Some(family))
}

pub(super) fn same_font_family(a: &str, b: &str) -> bool {
    yu_font::source::normalize_name(a) == yu_font::source::normalize_name(b)
}
