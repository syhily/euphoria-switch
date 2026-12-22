mod loader;
mod metadata;
mod snapshots;

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use anyhow::ensure;
use loader::LoadedScene;
use loader::SceneLoader;
use loader::compute_starts;
use metadata::ReviewMetadataInput;
use metadata::populate_review_metadata;
use serde_json::Value;
use serde_json::json;
use snapshots::collect_paths_and_snapshots;

use crate::review::Options;
use crate::review::SCENES;
use crate::review::corpus;
use crate::review::documents;
use crate::review::git;
use crate::review::key;
use crate::review::layout;
use crate::review::model::translation;
use crate::review::now;
use crate::review::progress;
use crate::review::render;
use crate::review::storage;
use crate::review::storage::Store;
use crate::review::token;
use crate::review::workflow::Review;

impl Review {
    pub fn build(opt: Options, last: Option<&Value>) -> Result<Self> {
        let mut opt = opt;
        crate::review::expand_route_paths(&mut opt)?;
        let root = &opt.root;
        progress::stage("reading HEAD and session");
        let head = git::head(root)?;
        let base = git::text(
            root,
            &[
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{}^{{commit}}", opt.base),
            ],
        )?;
        let mut store = Store::load(&opt, &head)?;
        let proposal = opt
            .pr
            .as_ref()
            .map(|pr| pr.info["headRefOid"].as_str().context("missing PR HEAD"))
            .transpose()?;
        let (aux, paths, mut skipped, snapshots) =
            collect_paths_and_snapshots(&base, &head, &opt, proposal, root, &store)?;
        let dirs: Vec<&str> = paths
            .iter()
            .filter_map(|p| Path::new(p).parent()?.to_str())
            .map(|p| if p.is_empty() { "." } else { p })
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();

        progress::stage("parsing review contracts");
        let mut docs = match &opt.partial_contracts {
            Some(fallback) => documents::Index::load_partial(root, fallback)?,
            None => documents::Index::load(root)?,
        };
        docs.contract.load_bindings(&root.join("localization/translate"))?;
        let starts = compute_starts(root)?;
        let stages: BTreeMap<_, _> = docs
            .scenes
            .keys()
            .map(|&id| (format!("s{id}"), docs.stage(id).to_owned()))
            .collect();
        if aux {
            docs.link_choices();
        }
        let full = opt.full || opt.paths.iter().any(|p| p == SCENES);
        let loader = SceneLoader {
            root,
            docs: &docs,
            starts: &starts,
            head: &head,
            base: &base,
            snapshots: &snapshots,
            proposal,
            full,
        };
        let mut scenes = BTreeMap::new();
        let mut views = vec![];
        let mut total = 0;
        for (index, path) in paths.iter().enumerate() {
            let id = path
                .rsplit('/')
                .next()
                .unwrap_or(path)
                .strip_suffix(".jsonl")
                .unwrap_or(path);
            progress::tick(
                index,
                paths.len(),
                format!("analyzing manuscript {id} · {total} changes accumulated"),
            );
            if let Some(loaded) = loader.load(&mut store, &mut skipped, path)? {
                let LoadedScene { scene, view, changes } = loaded;
                total += changes;
                let scene_id = scene.id.clone();
                ensure!(
                    scenes.insert(scene_id.clone(), scene).is_none(),
                    "duplicate scene ID {scene_id}"
                );
                views.push(view);
            }
        }
        let literal_translations: BTreeMap<String, String> = scenes.get("literals").map_or_default(|scene| {
            scene
                .work
                .iter()
                .filter_map(|row| Some((key(row).to_owned(), translation(row)?.to_owned())))
                .collect()
        });
        let address_forms = layout::addresses(&opt.project, &literal_translations).unwrap_or_else(|e| {
            eprintln!("failed to derive dynamic address forms: {e}");
            Vec::new()
        });
        if views.is_empty() && last.is_none() {
            bail!("no reviewable scene at specified path; try --full");
        }
        progress::tick(
            paths.len(),
            paths.len(),
            format!(
                "manuscript analysis complete · loaded {} scenes · {total} changes",
                scenes.len()
            ),
        );
        if !docs.routes_order.is_empty() {
            let route_rows: Vec<Value> = scenes
                .values()
                .filter(|scene| scene.id.strip_prefix('s').is_some_and(|num| num.parse::<u32>().is_ok()))
                .flat_map(|scene| scene.work.iter())
                .map(|r| serde_json::json!({"key": crate::review::key(r)}))
                .collect();
            docs.check_route_lines(&route_rows)?;
        }
        let id = token()?;
        progress::stage("building translation example library");
        let corpus = if dirs.is_empty() {
            json!([])
        } else {
            corpus::load(root, &dirs, &head, &base, &snapshots, &docs)?
        };
        progress::stage("reading script address interpolation");
        let slots = layout::slots(
            &opt.project,
            scenes.keys().filter_map(|id| id.strip_prefix('s')?.parse().ok()),
        )
        .unwrap_or_else(|e| {
            eprintln!("failed to read script interpolation: {e}");
            Value::Null
        });
        if slots.is_null() {
            eprintln!("script address interpolation not loaded; preview shows manuscript text only");
        }
        let pipeline = std::fs::read(opt.project.join("localization/translate/metadata.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .map_or(Value::Null, |meta| meta["meta"]["text_pipeline"].clone());
        let mut public = json!({"schema":1,"full":full,"startFull":opt.full||total==0,"reviewId":id,"title":"Euphoria 译文审校","headCommit":head,"base":opt.base,"baseCommit":base,"generatedAt":now()?,"stages":stages,"terms":docs.catalog.terms(),"slots":slots,"addresses":address_forms,"textPipeline":pipeline,"engineLayout":true});
        public["routeLines"] = docs.route_lines_json();
        public["initialRoute"] = json!(opt.route);
        public["routes"] = json!(
            docs.scenes
                .keys()
                .map(|&id| (format!("s{id}"), docs.route(id)))
                .collect::<BTreeMap<_, _>>()
        );
        populate_review_metadata(ReviewMetadataInput {
            corpus: &corpus,
            docs: &docs,
            last,
            opt: &opt,
            public: &mut public,
            scenes: &scenes,
            skipped: &skipped,
            views,
        });

        progress::stage("restoring session progress");
        store.restore(&mut public, &docs, &scenes)?;
        progress::stage("rendering page");
        let page = render::html(&public, opt.offline)?;
        storage::write(&opt.output, Some(&page))?;
        let took = progress::seconds().map_or_default(|secs| format!(" (took {secs:.1}s)"));
        println!(
            "generated {} scenes, {total} changes{took}: {}",
            scenes.len(),
            opt.output.display()
        );
        Ok(Self {
            opt,
            page,
            id,
            head,
            base,
            scenes,
            docs,
            store,
        })
    }
}
