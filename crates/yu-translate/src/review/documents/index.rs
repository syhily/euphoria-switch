mod cards;
mod parse;

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use anyhow::ensure;
use serde_json::Value;
use serde_json::json;

use crate::review::contract;
use crate::review::documents::CONTRACTS;
use crate::review::documents::Quotation;
use crate::review::documents::audit;
use crate::review::documents::files;
use crate::review::documents::legacy_files;
use crate::review::documents::policy;
use crate::review::documents::scenes;
use crate::review::documents::scenes::SceneInfo;
use crate::review::documents::schema;
use crate::review::documents::source_path;
use crate::review::documents::voices;

#[derive(Default)]
pub struct Index {
    pub(crate) docs: BTreeMap<String, Value>,
    pub(crate) signals: audit::Signals,
    pub(crate) passes: Vec<String>,
    pub(crate) revisions: BTreeMap<String, String>,
    pub(crate) refs: BTreeMap<String, Vec<String>>,
    pub(crate) guides: BTreeMap<u32, Vec<String>>,
    pub(crate) voices: voices::Voices,
    pub(crate) examples: BTreeMap<String, Vec<Value>>,
    pub(crate) routes: BTreeMap<u32, String>,
    pub(crate) routes_order: Vec<crate::review::documents::routes::RouteLine>,
    pub(crate) scenes: BTreeMap<u32, SceneInfo>,
    pub(crate) links: Vec<scenes::SceneLink>,
    pub(crate) quotations: Vec<Quotation>,
    pub catalog: crate::terms::Catalog,
    pub(crate) contract: contract::Contract,
    pub sources: BTreeMap<String, String>,
    pub(in crate::review) checks_fallback: Option<String>,
}

impl Index {
    pub fn load(root: &Path) -> Result<Self> {
        Self::load_with(root, true, None)
    }

    pub fn load_partial(root: &Path, checks_fallback: &str) -> Result<Self> {
        Self::load_with(
            root,
            root.join(CONTRACTS).join("checks.md").exists(),
            Some(checks_fallback),
        )
    }

    pub(crate) fn load_with(root: &Path, required: bool, checks_fallback: Option<&str>) -> Result<Self> {
        let dir = root.join(CONTRACTS);
        let mut sources = BTreeMap::new();
        for name in files() {
            let path = dir.join(name);
            if !required && !path.exists() {
                continue;
            }
            let raw = std::fs::read_to_string(&path)
                .with_context(|| format!("missing or unreadable contract {}", source_path(name)))?;
            sources.insert(source_path(name), raw.replace("\r\n", "\n"));
        }
        if required {
            for item in std::fs::read_dir(&dir)? {
                let name = item?.file_name();
                let name = name.to_string_lossy();
                ensure!(
                    !name.ends_with(".md") || files().any(|f| f == name),
                    "unregistered contract {CONTRACTS}/{name}; place freeform documents at the top level of docs/translate/"
                );
            }
            schema::validate(&sources)?;
        }
        Self::from_sources(sources, checks_fallback)
    }
    pub(crate) fn load_baseline(root: &Path) -> Result<Self> {
        let dir = root.join(CONTRACTS);
        if dir.is_dir() {
            let mut sources = BTreeMap::new();
            for name in files() {
                let path = dir.join(name);
                if path.is_file() {
                    sources.insert(source_path(name), std::fs::read_to_string(&path)?.replace("\r\n", "\n"));
                }
            }
            return Self::from_sources(sources, None);
        }
        let mut sources = BTreeMap::new();
        for path in legacy_files() {
            sources.insert(
                path.clone(),
                std::fs::read_to_string(root.join(&path))?.replace("\r\n", "\n"),
            );
        }
        Self::from_sources(sources, None)
    }
    pub(crate) fn from_sources(mut sources: BTreeMap<String, String>, checks_fallback: Option<&str>) -> Result<Self> {
        let mut index = Self {
            checks_fallback: checks_fallback.map(str::to_owned),
            ..Self::default()
        };
        let legacy = sources.contains_key("docs/translate/style-guide.md");
        if legacy {
            for name in files() {
                if let Some(raw) = sources.remove(&format!("docs/translate/{name}")) {
                    sources.insert(source_path(name), raw);
                }
            }
            let Some(style) = sources.remove("docs/translate/style-guide.md") else {
                bail!("historical style guide is missing");
            };
            let (voices, checks) = style
                .split_once("## 机械检查契约")
                .context("historical version is missing mechanical check contract")?;
            sources.insert(source_path("voices.md"), voices.replace("style-guide.", "voices."));
            sources.insert(
                source_path("checks.md"),
                format!("## 机械检查契约{checks}").replace("style-guide.checks", "checks.mechanical"),
            );
        }
        let required = sources.contains_key(&source_path("checks.md"));
        for name in files() {
            if let Some(raw) = sources.get(&source_path(name)).map(String::as_str) {
                if matches!(name, "glossary.md" | "terminology.md") {
                    index.catalog.parse(name, raw)?;
                }
                if name == "scenes.md" {
                    index.parse_scenes(raw)?;
                    index.parse_routes(raw)?;
                    index.register_route_docs();
                }
                if matches!(name, "voices.md" | "voice-decisions.md") {
                    index.parse_voices(name, raw)?;
                }
                index.parse(name, raw);
            }
        }
        if required {
            ensure!(!index.scenes.is_empty(), "scenes.md is missing segment index");
        }
        let contract = index.sources.get(&source_path("checks.md")).map(String::as_str);
        let Some(raw) = contract.or(checks_fallback) else {
            bail!("checks.md is missing mechanical check contract");
        };
        index.contract.parse(raw)?;
        for (id, spec) in index.contract.specs() {
            if let Some(raw) = contract {
                let Some((_, line_part)) = spec.doc.split_once(":L") else {
                    continue;
                };
                let n = line_part.parse::<usize>()?;
                if let Some(line) = raw.lines().nth(n - 1) {
                    index.docs.insert(
                        spec.doc.clone(),
                        json!({"id":spec.doc,"path":source_path("checks.md"),"line":n,"title":id,"excerpt":line}),
                    );
                }
            }
        }
        let scenes = index
            .scenes
            .iter()
            .map(|(&id, _)| {
                (
                    id,
                    (
                        index.route(id).to_owned(),
                        index.stage(id).to_owned(),
                        index.is_h_scene(id),
                    ),
                )
            })
            .collect();
        index.catalog.compile(scenes)?;
        index.signals(required)?;
        if required && !legacy {
            index.review_prompts()?;
        }
        Ok(index)
    }
    pub fn metadata(&self) -> Value {
        let mut data = policy().clone();
        let Some(map) = data.as_object_mut() else {
            return data;
        };
        map.insert("sources".into(), json!(self.sources));
        for k in ["rules", "files"] {
            map.remove(k);
        }
        data["contractRules"] = json!(
            self.contract
                .specs()
                .filter_map(|(id, s)| s.block.then_some(id))
                .collect::<Vec<_>>()
        );
        data["passes"] = json!(self.passes);
        data["documents"] = json!(self.docs);
        data["revisions"] = json!(self.revisions);
        data
    }
}
