mod parse;
use parse::parse_profile;
pub use parse::{parse_api_mask, parse_bson, parse_custom_api_sets};
mod bson;
use bson::bson_document;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use yu_format::text::{CharMap, TextRule, TextTransform, TunnelTable};

use crate::json::{self, Value};
use crate::patch::PatchFont;
use crate::project::Project;
use crate::Failure;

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
    (
        "gettextextentpoint",
        &["gettextextentpointa", "gettextextentpointw"],
    ),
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
    (
        "messageboxindirect",
        &["messageboxindirecta", "messageboxindirectw"],
    ),
    ("msg", &["nccreate", "settext"]),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UifProfile {
    pub render: TextTransform,

    pub ui: TextTransform,

    pub font: Option<PatchFont>,

    pub window_title: Option<String>,

    pub tunnel: Option<TunnelTable>,

    pub conversion_codepage: u32,

    pub evidence: Vec<String>,
}

impl UifProfile {
    #[must_use]
    pub fn summary(&self) -> String {
        format!(
            "render_rules={} ui_rules={} font={} title={} tunnel={} codepage={}",
            self.render.rules.len(),
            self.ui.rules.len(),
            self.font
                .as_ref()
                .map_or_else(|| "-".to_string(), |f| f.path.display().to_string()),
            self.window_title.as_deref().unwrap_or("-"),
            self.tunnel.is_some(),
            self.conversion_codepage
        )
    }

    #[must_use]
    pub fn apply_ui(&self, text: &str) -> String {
        if self.ui.is_empty() {
            text.to_string()
        } else {
            self.ui.apply(text)
        }
    }
}

pub fn detect(project: &Project) -> Result<Option<UifProfile>, Failure> {
    let root = project.root();
    let Some((path, value)) = load_config(root)? else {
        return Ok(None);
    };
    parse_profile(&path, root, &value)
}

fn load_config(root: &Path) -> Result<Option<(PathBuf, Value)>, Failure> {
    let mut dir = Some(root);
    while let Some(current) = dir {
        let json_path = current.join("uif_config.json");
        if json_path.is_file() {
            let text = std::fs::read_to_string(&json_path).map_err(|e| {
                Failure::runtime(format!("failed to read {}: {e}", json_path.display()))
            })?;

            let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
            let text = strip_json_comments(text);
            let value = json::parse(&text)
                .map_err(|e| Failure::runtime(format!("uif_config.json parse failed: {e}")))?;
            return Ok(Some((json_path, value)));
        }
        let dat_path = current.join("uif_config.dat");
        if dat_path.is_file() {
            let bytes = std::fs::read(&dat_path).map_err(|e| {
                Failure::runtime(format!("failed to read {}: {e}", dat_path.display()))
            })?;
            let value = parse_bson(&bytes).map_err(|e| {
                Failure::runtime(format!("uif_config.dat (BSON) parse failed: {e}"))
            })?;
            return Ok(Some((dat_path, value)));
        }
        dir = current.parent();
    }
    Ok(None)
}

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
                evidence.push(format!(
                    "uif: memory_patcher patches={patches} (unsupported)"
                ));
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApiMask {
    All,
    Set(BTreeSet<String>),
}

impl ApiMask {
    pub fn matches(&self, api: &str) -> bool {
        match self {
            ApiMask::All => true,
            ApiMask::Set(set) => set.contains(api),
        }
    }
}

fn collect_mask(
    value: &Value,
    custom_sets: &BTreeMap<String, BTreeSet<String>>,
    set: &mut BTreeSet<String>,
    all: &mut bool,
    evidence: &mut Vec<String>,
) {
    match value {
        Value::Array(items) => {
            for item in items {
                collect_mask(item, custom_sets, set, all, evidence);
            }
        }
        Value::String(name) => {
            let name = name.trim();
            if name == "*" {
                *all = true;
            } else if let Some(set_name) = name.strip_prefix('@') {
                let key = set_name.to_ascii_lowercase();
                if let Some(members) = custom_sets.get(&key) {
                    set.extend(members.iter().cloned());
                } else if let Some(members) = default_api_set(&key) {
                    set.extend(members.iter().map(|m| (*m).to_string()));
                } else {
                    log::warn!(
                        target: "yu-engine::uif",
                        "[uif] unknown api set `@{set_name}` (ignored per UIF behavior)"
                    );
                    evidence.push(format!("uif: unknown api set @{set_name}"));
                }
            } else if !name.is_empty() {
                set.insert(name.to_ascii_lowercase());
            }
        }
        _ => {}
    }
}

fn default_api_set(name: &str) -> Option<&'static [&'static str]> {
    DEFAULT_API_SETS
        .iter()
        .find(|(set, _)| *set == name)
        .map(|(_, members)| *members)
}

fn all_api_names() -> BTreeSet<String> {
    RENDER_APIS
        .iter()
        .chain(UI_APIS)
        .map(|name| (*name).to_string())
        .collect()
}

#[derive(Clone, Copy)]
enum Sink {
    Render,
    Ui,
}

fn mask_applies(rule: &ApiMask, enabled: &ApiMask, sink: Sink) -> bool {
    let apis: &[&str] = match sink {
        Sink::Render => RENDER_APIS,
        Sink::Ui => UI_APIS,
    };
    apis.iter()
        .any(|api| rule.matches(api) && enabled.matches(api))
}

fn enabled(section: &Value) -> bool {
    section.get("enable").and_then(Value::as_bool) == Some(true)
}

fn resolve_relative(root: &Path, rel: &str) -> PathBuf {
    let path = PathBuf::from(rel);
    if path.is_absolute() {
        path
    } else {
        root.join(path)
    }
}

fn char_map_lenient(source: Option<&str>, target: Option<&str>, context: &str) -> Option<CharMap> {
    let (Some(source), Some(target)) = (source, target) else {
        return None;
    };
    let source: Vec<char> = source.chars().collect();
    let target: Vec<char> = target.chars().collect();
    if source.len() != target.len() {
        log::warn!(
            target: "yu-engine::uif",
            "[uif] {context}: source {} chars, target {} chars; the shorter length wins per UIF behavior",
            source.len(),
            target.len()
        );
    }
    let count = source.len().min(target.len());
    if count == 0 {
        return None;
    }
    let source: String = source[..count].iter().collect();
    let target: String = target[..count].iter().collect();
    CharMap::from_pairs(&source, &target).ok()
}

fn tunnel_from_mapping(mapping: &str) -> Result<TunnelTable, Failure> {
    let mut bytes = Vec::with_capacity(mapping.len().saturating_mul(2));
    for unit in mapping.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    TunnelTable::from_bytes(&bytes)
        .map_err(|d| Failure::runtime(format!("invalid UIF tunnel_mapping: {d}")))
}

fn read_exact<const N: usize>(bytes: &[u8], at: usize, end: usize) -> Result<[u8; N], String> {
    if at + N > end || at + N > bytes.len() {
        return Err("BSON read out of bounds".to_string());
    }
    let mut out = [0u8; N];
    out.copy_from_slice(&bytes[at..at + N]);
    Ok(out)
}

fn read_i32(bytes: &[u8], at: usize, end: usize) -> Result<i32, String> {
    let raw = read_exact::<4>(bytes, at, end)?;
    Ok(i32::from_le_bytes(raw))
}
