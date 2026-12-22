use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::Path;
use std::path::PathBuf;

use yu_format::json::Value;
use yu_format::text::CharMap;
use yu_format::text::TunnelTable;

use crate::Failure;
use crate::uif::DEFAULT_API_SETS;
use crate::uif::RENDER_APIS;
use crate::uif::UI_APIS;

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

pub(super) fn collect_mask(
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

pub(super) fn default_api_set(name: &str) -> Option<&'static [&'static str]> {
    DEFAULT_API_SETS
        .iter()
        .find(|(set, _)| *set == name)
        .map(|(_, members)| *members)
}

pub(super) fn all_api_names() -> BTreeSet<String> {
    RENDER_APIS
        .iter()
        .chain(UI_APIS)
        .map(|name| (*name).to_string())
        .collect()
}

#[derive(Clone, Copy)]
pub(super) enum Sink {
    Render,
    Ui,
}

pub(super) fn mask_applies(rule: &ApiMask, enabled: &ApiMask, sink: Sink) -> bool {
    let apis: &[&str] = match sink {
        Sink::Render => RENDER_APIS,
        Sink::Ui => UI_APIS,
    };
    apis.iter().any(|api| rule.matches(api) && enabled.matches(api))
}

pub(super) fn enabled(section: &Value) -> bool {
    section.get("enable").and_then(Value::as_bool) == Some(true)
}

pub(super) fn resolve_relative(root: &Path, rel: &str) -> PathBuf {
    let path = PathBuf::from(rel);
    if path.is_absolute() { path } else { root.join(path) }
}

pub(super) fn char_map_lenient(source: Option<&str>, target: Option<&str>, context: &str) -> Option<CharMap> {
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

pub(super) fn tunnel_from_mapping(mapping: &str) -> Result<TunnelTable, Failure> {
    let mut bytes = Vec::with_capacity(mapping.len().saturating_mul(2));
    for unit in mapping.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    TunnelTable::from_bytes(&bytes).map_err(|d| Failure::runtime(format!("invalid UIF tunnel_mapping: {d}")))
}

pub(super) fn read_exact<const N: usize>(bytes: &[u8], at: usize, end: usize) -> Result<[u8; N], yu_diag::Diag> {
    if at + N > end || at + N > bytes.len() {
        return Err(
            yu_diag::Diag::recoverable(yu_format::code::TRUNCATED, yu_diag::Boundary::Format)
                .with_detail("BSON read out of bounds"),
        );
    }
    let mut out = [0u8; N];
    out.copy_from_slice(&bytes[at..at + N]);
    Ok(out)
}

pub(super) fn read_i32(bytes: &[u8], at: usize, end: usize) -> Result<i32, yu_diag::Diag> {
    let raw = read_exact::<4>(bytes, at, end)?;
    Ok(i32::from_le_bytes(raw))
}
