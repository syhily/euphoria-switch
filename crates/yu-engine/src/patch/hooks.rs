use std::path::Path;
use std::path::PathBuf;

use crate::Failure;
use crate::patch::PatchProfile;
use crate::patch::detect_patch_font;
use crate::project::Project;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HookFont {
    pub name: Option<String>,

    pub file: Option<String>,
}

pub(super) const HOOK_INI_MAX_BYTES: u64 = 256 * 1024;

pub(super) fn attach_patch_font(profile: &mut PatchProfile, project: &Project) -> Result<(), Failure> {
    if profile.font.is_some() {
        return Ok(());
    }
    let Some(font) = detect_patch_font(project)? else {
        return Ok(());
    };
    profile.evidence.push(font.source.clone());
    profile.font = Some(font);
    Ok(())
}

pub(super) fn find_hook_ini(root: &Path) -> Option<PathBuf> {
    for dir in [root.to_path_buf(), root.join("data")] {
        let direct = dir.join("hook.ini");
        if direct.is_file() {
            return Some(direct);
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut hits: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.eq_ignore_ascii_case("hook.ini"))
            })
            .collect();
        hits.sort();
        if let Some(hit) = hits.into_iter().next() {
            return Some(hit);
        }
    }
    None
}

pub fn parse_hook_font(bytes: &[u8]) -> HookFont {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = String::from_utf8_lossy(bytes);
    let mut out = HookFont::default();
    let mut section = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_ascii_lowercase();
            continue;
        }
        if section != "font" {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim().trim_matches(|ch| ch == '"' || ch == '\'').trim();
        if value.is_empty() {
            continue;
        }
        match key.as_str() {
            "fontname" => out.name = Some(value.to_string()),
            "fontfilename" => out.file = Some(value.to_string()),
            _ => {}
        }
    }
    out
}
