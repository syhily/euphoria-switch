mod index;
pub use index::Index;

mod audit;
mod guidance;
pub mod inventory;
mod revisions;
pub mod scenes;
pub mod schema;
mod voices;
use super::model::Scene;
use super::*;
use regex::Regex;
pub(super) use scenes::SceneInfo;
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::LazyLock;

pub const CONTRACTS: &str = "docs/translate/contracts";
pub(crate) fn legacy_files() -> impl Iterator<Item = String> {
    files()
        .filter(|n| !matches!(*n, "voices.md" | "checks.md"))
        .chain(["style-guide.md"])
        .map(|n| format!("docs/translate/{n}"))
}
pub fn source_path(name: &str) -> String {
    format!("{CONTRACTS}/{name}")
}
fn files() -> impl Iterator<Item = &'static str> {
    policy()["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap())
}

pub fn policy() -> &'static Value {
    static DATA: LazyLock<Value> =
        LazyLock::new(|| serde_json::from_str(include_str!("policy.json")).expect("review policy"));
    &DATA
}
pub struct Quotation {
    keys: Vec<String>,
    endpoints: Vec<String>,
    doc: String,
    text: String,
}
fn numbers(s: &str) -> Vec<u32> {
    static NUM: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"([0-9]+)(?:[–~-]([0-9]+))?").unwrap());
    let mut out = vec![];
    for cap in NUM.captures_iter(s) {
        if let Ok(first) = cap[1].parse::<u32>() {
            let last = cap
                .get(2)
                .and_then(|m| m.as_str().parse().ok())
                .unwrap_or(first);
            if last.saturating_sub(first) <= 1000 {
                out.extend(first..=last);
            }
        }
    }
    out
}
fn heading(line: &str) -> Option<(usize, &str)> {
    let (h, title) = line.split_once(' ')?;
    ((2..=4).contains(&h.len()) && h.bytes().all(|b| b == b'#')).then_some((h.len(), title.trim()))
}
