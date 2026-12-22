use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Context;
use anyhow::Result;

use crate::review::AUX;
use crate::review::SCENES;
use crate::review::documents;
use crate::review::field;
use crate::review::hash;
use crate::review::model::Scene;
use crate::review::parse_rows;
use crate::review::proposals;
use crate::review::storage::Store;
use crate::review::storage::optional;
use crate::review::workflow::safe_path;
use crate::review::workflow::view::view;

pub(super) fn compute_starts(root: &Path) -> Result<BTreeMap<String, (usize, usize)>> {
    let mut starts = BTreeMap::new();
    if !root.join(SCENES).is_dir() {
        return Ok(starts);
    }
    let mut first = 1;
    for file in crate::scene_files(&root.join(SCENES)).map_err(anyhow::Error::msg)? {
        let id = file
            .file_stem()
            .and_then(|s| s.to_str())
            .context("invalid scene filename")?
            .to_owned();
        let content = std::fs::read_to_string(safe_path(root, &format!("{SCENES}/{id}.jsonl"))?)?;
        let count = content.lines().filter(|l| !l.trim().is_empty()).count();
        starts.insert(id, (first, count));
        first += count;
    }
    Ok(starts)
}

pub(super) struct SceneLoader<'a> {
    pub root: &'a Path,
    pub docs: &'a documents::Index,
    pub starts: &'a BTreeMap<String, (usize, usize)>,
    pub head: &'a str,
    pub base: &'a str,
    pub snapshots: &'a BTreeMap<String, BTreeMap<String, Vec<u8>>>,
    pub proposal: Option<&'a str>,
    pub full: bool,
}

pub(super) struct LoadedScene {
    pub scene: Scene,
    pub view: serde_json::Value,
    pub changes: u64,
}

impl SceneLoader<'_> {
    pub(super) fn load(&self, store: &mut Store, skipped: &mut Vec<String>, path: &str) -> Result<Option<LoadedScene>> {
        let root = self.root;
        let docs = self.docs;
        let file = safe_path(root, path)?;
        let id = file
            .file_stem()
            .and_then(|s| s.to_str())
            .context("invalid filename")?
            .to_owned();
        let data = optional(&file)?;
        let digest = data.as_deref().map(hash);
        let original = store.original(&id, path, data)?;
        let rows = |rev: &str| parse_rows(self.snapshots[rev].get(path).map_or(&[], Vec::as_slice), path);
        let base_rows = rows(self.base)?;
        let work = parse_rows(original.as_deref().unwrap_or_default(), path)?;
        if work.is_empty() && base_rows.is_empty() {
            return Ok(None);
        }

        let aux = matches!(id.as_str(), "choices" | "literals");
        let jp_field = if aux { "text" } else { "japanese" };
        let human_field = if aux { "text" } else { "human" };
        let read_reference = |suffix: &str, field_name: &str| -> Result<_> {
            let source = file.with_extension(suffix);
            let rows = parse_rows(&optional(&source)?.unwrap_or_default(), &source.display().to_string())?;
            Ok(field(rows, field_name))
        };
        let jp_name = proposals::reference_name(path, ".jp.jsonl");
        let jp_bytes = optional(&file.with_extension("jp.jsonl"))?;
        let jp = field(parse_rows(jp_bytes.as_deref().unwrap_or_default(), &jp_name)?, jp_field);
        let human = read_reference("human.jsonl", human_field)?;
        let empty = documents::SceneInfo::default();
        let meta = id
            .strip_prefix('s')
            .and_then(|s| s.parse::<u32>().ok())
            .and_then(|num| docs.scenes.get(&num))
            .unwrap_or(&empty);
        let first = self.starts.get(&id).filter(|(_, n)| *n == work.len()).map(|(f, _)| *f);

        let mut scene = Scene {
            offers: None,
            id: id.clone(),
            path: path.to_owned(),
            original,
            digest,
            base: if self.proposal.is_some() {
                vec![]
            } else {
                base_rows.clone()
            },
            work,
            head: rows(self.head)?,
            remote: None,
            jp,
            h: meta.h,
            pairs: BTreeMap::new(),
        };
        scene.index();

        if let Some(oid) = self.proposal {
            let remote = rows(oid)?;
            let old_jp = proposals::japanese(
                &self.snapshots[self.base],
                &jp_name,
                jp_field,
                jp_bytes.as_deref(),
                &scene.jp,
            )?;
            let remote_jp =
                proposals::japanese(&self.snapshots[oid], &jp_name, jp_field, jp_bytes.as_deref(), &scene.jp)?;
            scene.offers = Some(proposals::compare(
                &scene, &base_rows, &remote, &old_jp, &remote_jp, skipped,
            ));
            scene.remote = Some(remote);
        }

        let data = view(&scene, docs, meta, first, &human)?;
        let changes = data["changeCount"].as_u64().unwrap_or(0);
        let keep = changes > 0
            || AUX.contains(&path)
            || (self.full && (aux || id.starts_with('s') && id[1..].parse::<u32>().is_ok()));
        if !keep {
            return Ok(None);
        }
        store.record(&scene)?;
        Ok(Some(LoadedScene {
            scene,
            view: data,
            changes,
        }))
    }
}
