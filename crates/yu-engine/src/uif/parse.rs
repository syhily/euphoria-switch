mod font_manager;
mod profile;

use std::collections::BTreeMap;
use std::collections::BTreeSet;

pub(super) use profile::parse_profile;
use yu_format::json::Value;

use crate::Failure;
use crate::uif::ApiMask;
use crate::uif::api_mask::all_api_names;
use crate::uif::api_mask::collect_mask;
use crate::uif::bson::bson_document;

pub fn parse_api_mask(
    value: Option<&Value>,
    custom_sets: &BTreeMap<String, BTreeSet<String>>,
    evidence: &mut Vec<String>,
) -> ApiMask {
    let Some(value) = value else {
        return ApiMask::All;
    };
    if value.is_null() {
        return ApiMask::All;
    }
    let mut set = BTreeSet::new();
    let mut all = false;
    collect_mask(value, custom_sets, &mut set, &mut all, evidence);
    if all { ApiMask::All } else { ApiMask::Set(set) }
}

pub fn parse_custom_api_sets(text_processor: &Value, evidence: &mut Vec<String>) -> BTreeMap<String, BTreeSet<String>> {
    let mut custom = BTreeMap::new();
    let Some(object) = text_processor.get("api_sets").and_then(Value::as_object) else {
        return custom;
    };
    for (name, value) in object {
        let mask = parse_api_mask(Some(value), &custom, evidence);
        let members = match mask {
            ApiMask::All => all_api_names(),
            ApiMask::Set(set) => set,
        };
        custom.insert(name.to_ascii_lowercase(), members);
    }
    if !custom.is_empty() {
        evidence.push(format!("uif: custom api_sets={}", custom.len()));
    }
    custom
}

pub(crate) fn parse_string_list(value: &Value) -> Result<Vec<String>, Failure> {
    match value {
        Value::String(text) => Ok(vec![text.clone()]),
        Value::Array(items) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| Failure::runtime("a non-string appeared in a uif rule array"))
            })
            .collect(),
        _ => Err(Failure::runtime("uif rule fields must be a string or a string array")),
    }
}

pub(crate) fn parse_pairs(rule: &Value, context: &str) -> Result<Vec<(String, String)>, Failure> {
    let matches = rule
        .get("match")
        .map(parse_string_list)
        .transpose()?
        .unwrap_or_default();
    let replacements = rule
        .get("replacement")
        .map(parse_string_list)
        .transpose()?
        .unwrap_or_default();
    if matches.len() != replacements.len() {
        log::warn!(
            target: "yu-engine::uif",
            "[uif] {context}: {} match entries, {} replacement entries; the shorter length wins per UIF behavior",
            matches.len(),
            replacements.len()
        );
    }
    let count = matches.len().min(replacements.len());
    Ok(matches.into_iter().zip(replacements).take(count).collect())
}

pub fn parse_bson(raw: &[u8]) -> Result<Value, yu_diag::Diag> {
    let mut bytes = raw.to_vec();
    for byte in &mut bytes {
        *byte ^= 0xff;
    }
    let (value, used) = bson_document(&bytes, 0)?;
    if used != bytes.len() {
        return Err(
            yu_diag::Diag::recoverable(yu_format::code::COUNT, yu_diag::Boundary::Format).with_detail(format!(
                "{} extra bytes after the BSON",
                bytes.len().saturating_sub(used)
            )),
        );
    }
    Ok(value)
}
