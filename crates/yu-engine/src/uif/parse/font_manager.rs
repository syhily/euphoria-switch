use std::path::Path;

use yu_format::json::Value;

use crate::Failure;
use crate::patch::PatchFont;
use crate::uif::api_mask::enabled;
use crate::uif::api_mask::resolve_relative;
use crate::uif::parse::parse_string_list;
use crate::uif::pick_font_for_face;

pub(crate) fn parse_font_manager(
    root: &Path,
    section: Option<&Value>,
    evidence: &mut Vec<String>,
) -> Result<Option<PatchFont>, Failure> {
    let Some(section) = section.filter(|s| enabled(s)) else {
        return Ok(None);
    };
    let spoof_creation = section.get("spoof_creation").filter(|s| enabled(s));
    let override_face = spoof_creation
        .and_then(|s| s.get("override_face"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let override_charset = spoof_creation
        .and_then(|s| s.get("override_charset"))
        .and_then(Value::as_u64);
    let spoof_enumeration = section.get("spoof_enumeration").filter(|s| enabled(s));
    if spoof_enumeration.is_some() {
        evidence.push("uif: font_manager spoof_enumeration (ignored by renderer)".to_string());
    }
    if let Some(charset) = override_charset {
        evidence.push(format!("uif: font_manager override_charset={charset} (ignored)"));
    }

    let files = section
        .get("resource_files")
        .map(parse_string_list)
        .transpose()?
        .unwrap_or_default();
    if files.is_empty() {
        if override_face.is_some() {
            log::warn!(
                target: "yu-engine::uif",
                "[uif] font_manager has override_face but no resource_files; cannot inject the font"
            );
        }
        return Ok(None);
    }
    let mut existing = Vec::new();
    for rel in &files {
        let path = resolve_relative(root, rel);
        if path.is_file() {
            existing.push(path);
        } else {
            log::warn!(
                target: "yu-engine::uif",
                "[uif] a font_manager resource font does not exist: {}",
                path.display()
            );
        }
    }
    if existing.is_empty() {
        return Ok(None);
    }
    if existing.len() > 1 {
        log::warn!(
            target: "yu-engine::uif",
            "[uif] font_manager has {} resource fonts; the kernel currently takes over one (preferring the override_face match)",
            existing.len()
        );
    }

    let force = spoof_creation.is_some() && override_face.is_some();
    let chosen = if force {
        match pick_font_for_face(&existing, override_face.as_deref()) {
            Some(index) => index,
            None => {
                log::warn!(
                    target: "yu-engine::uif",
                    "[uif] the resource font's family does not match override_face `{}`; taking the first font",
                    override_face.as_deref().unwrap_or("")
                );
                0
            }
        }
    } else {
        0
    };
    let path = existing[chosen].clone();
    let size = std::fs::metadata(&path)
        .map_err(|e| Failure::runtime(format!("failed to read {}: {e}", path.display())))?
        .len();
    if size == 0 {
        return Err(Failure::runtime(format!(
            "UIF font {} is an empty file",
            path.display()
        )));
    }
    if size > PatchFont::MAX_BYTES {
        return Err(Failure::runtime(format!(
            "UIF font {} exceeds {}MiB",
            path.display(),
            PatchFont::MAX_BYTES / (1024 * 1024)
        )));
    }
    evidence.push(format!(
        "uif: font_manager {} face={} force={}",
        path.display(),
        override_face.as_deref().unwrap_or("-"),
        force
    ));
    Ok(Some(PatchFont {
        path,
        declared_name: override_face,
        source: "uif:font_manager".to_string(),
        force,
    }))
}
