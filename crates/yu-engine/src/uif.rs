mod api_mask;
mod bson;
mod parse;
mod profile;

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::Path;
use std::path::PathBuf;

pub use api_mask::ApiMask;
use api_mask::Sink;
use api_mask::all_api_names;
use api_mask::char_map_lenient;
use api_mask::collect_mask;
use api_mask::enabled;
use api_mask::mask_applies;
use api_mask::read_exact;
use api_mask::read_i32;
use api_mask::resolve_relative;
use api_mask::tunnel_from_mapping;
use bson::bson_document;
pub use parse::parse_api_mask;
pub use parse::parse_bson;
pub use parse::parse_custom_api_sets;
use parse::parse_profile;
pub use profile::UifProfile;
pub use profile::detect;
use yu_format::text::CharMap;
use yu_format::text::TextRule;
use yu_format::text::TextTransform;
use yu_format::text::TunnelTable;

use crate::Failure;
use crate::json::Value;
use crate::json::{self};
use crate::patch::PatchFont;
use crate::project::Project;

const UIF_KEYS: &[&str] = &[
    "injector",
    "allocate_console",
    "start_suspended",
    "character_substitution",
    "text_processor",
    "file_monitor",
    "font_manager",
    "locale_emulator",
    "window_manager",
    "memory_patcher",
    "play_timer",
    "custom_feature",
    "tunnel_decoder",
];

const RENDER_APIS: &[&str] = &[
    "isdbcsleadbyte",
    "isdbcsleadbyteex",
    "multibytetowidechar",
    "getglyphoutlinea",
    "getglyphoutlinew",
    "gettextextentexpointa",
    "gettextextentexpointw",
    "gettextextentpoint32a",
    "gettextextentpoint32w",
    "gettextextentpointa",
    "gettextextentpointw",
    "textouta",
    "textoutw",
    "exttextouta",
    "exttextoutw",
    "drawtexta",
    "drawtextw",
    "drawtextexa",
    "drawtextexw",
    "graystringa",
    "graystringw",
    "tabbedtextouta",
    "tabbedtextoutw",
];

const UI_APIS: &[&str] = &[
    "appendmenua",
    "appendmenuw",
    "insertmenua",
    "insertmenuw",
    "insertmenuitema",
    "insertmenuitemw",
    "modifymenua",
    "modifymenuw",
    "setmenuiteminfoa",
    "setmenuiteminfow",
    "setdlgitemtexta",
    "setdlgitemtextw",
    "messageboxa",
    "messageboxw",
    "messageboxexa",
    "messageboxexw",
    "messageboxindirecta",
    "messageboxindirectw",
    "defwindowproca",
    "defwindowprocw",
    "defdlgproca",
    "defdlgprocw",
    "nccreate",
    "settext",
];

const DEFAULT_API_SETS: &[(&str, &[&str])] = &[
    ("getglyphoutline", &["getglyphoutlinea", "getglyphoutlinew"]),
    (
        "gettextextentexpoint",
        &["gettextextentexpointa", "gettextextentexpointw"],
    ),
    (
        "gettextextentpoint32",
        &["gettextextentpoint32a", "gettextextentpoint32w"],
    ),
    ("gettextextentpoint", &["gettextextentpointa", "gettextextentpointw"]),
    ("textout", &["textouta", "textoutw"]),
    ("exttextout", &["exttextouta", "exttextoutw"]),
    ("appendmenu", &["appendmenua", "appendmenuw"]),
    ("insertmenu", &["insertmenua", "insertmenuw"]),
    ("insertmenuitem", &["insertmenuitema", "insertmenuitemw"]),
    ("modifymenu", &["modifymenua", "modifymenuw"]),
    ("setmenuiteminfo", &["setmenuiteminfoa", "setmenuiteminfow"]),
    ("setdlgitemtext", &["setdlgitemtexta", "setdlgitemtextw"]),
    ("drawtext", &["drawtexta", "drawtextw"]),
    ("drawtextex", &["drawtextexa", "drawtextexw"]),
    ("graystring", &["graystringa", "graystringw"]),
    ("tabbedtextout", &["tabbedtextouta", "tabbedtextoutw"]),
    ("messagebox", &["messageboxa", "messageboxw"]),
    ("messageboxex", &["messageboxexa", "messageboxexw"]),
    ("messageboxindirect", &["messageboxindirecta", "messageboxindirectw"]),
    ("msg", &["nccreate", "settext"]),
];

pub fn strip_json_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    let mut escaped = false;
    while let Some(ch) = chars.next() {
        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        if ch == '"' {
            in_string = true;
            out.push(ch);
            continue;
        }
        if ch == '/' {
            match chars.peek().copied() {
                Some('/') => {
                    chars.next();
                    for next in chars.by_ref() {
                        if next == '\n' {
                            out.push('\n');
                            break;
                        }
                    }
                    continue;
                }
                Some('*') => {
                    chars.next();

                    out.push(' ');
                    let mut prev = '\0';
                    for next in chars.by_ref() {
                        if prev == '*' && next == '/' {
                            break;
                        }
                        prev = next;
                    }
                    continue;
                }
                _ => {}
            }
        }
        out.push(ch);
    }
    out
}

fn warn_unsupported_features(object: &BTreeMap<String, Value>, evidence: &mut Vec<String>) {
    if let Some(section) = object.get("file_monitor") {
        if enabled(section) {
            let actions = section
                .get("actions")
                .and_then(Value::as_array)
                .map_or(0, |items| items.len());
            if actions > 0 || section.get("log_all").and_then(Value::as_bool) == Some(true) {
                log::warn!(
                    target: "yu-engine::uif",
                    "[uif] file_monitor has {actions} actions; the kernel does not emulate file redirection, so the patch may lack resources"
                );
                evidence.push(format!("uif: file_monitor actions={actions} (unsupported)"));
            }
        }
    }
    if let Some(section) = object.get("memory_patcher") {
        if enabled(section) {
            let patches = section
                .get("patches")
                .and_then(Value::as_object)
                .map_or(0, |items| items.len());
            if patches > 0 {
                log::warn!(
                    target: "yu-engine::uif",
                    "[uif] memory_patcher has {patches} memory patches; the kernel does not rewrite process memory"
                );
                evidence.push(format!("uif: memory_patcher patches={patches} (unsupported)"));
            }
        }
    }
    if let Some(section) = object.get("custom_feature") {
        if enabled(section) {
            log::warn!(
                target: "yu-engine::uif",
                "[uif] custom_feature needs custom DLL loading; the kernel performs no injection"
            );
            evidence.push("uif: custom_feature (unsupported)".to_string());
        }
    }
    if object.get("locale_emulator").is_some_and(enabled) {
        log::info!(
            target: "yu-engine::uif",
            "[uif] locale_emulator is a Windows host behavior; the kernel handles codecs itself; ignored"
        );
        evidence.push("uif: locale_emulator (host-level, ignored)".to_string());
    }
}

fn pick_font_for_face(files: &[PathBuf], face: Option<&str>) -> Option<usize> {
    let face = face?.to_ascii_lowercase();
    for (index, path) in files.iter().enumerate() {
        let Ok(meta) = std::fs::metadata(path) else {
            continue;
        };
        if meta.len() == 0 || meta.len() > PatchFont::MAX_BYTES {
            continue;
        }
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        if yu_font::families_from_bytes(&bytes)
            .iter()
            .any(|family| family.to_ascii_lowercase() == face)
        {
            return Some(index);
        }
    }
    None
}
