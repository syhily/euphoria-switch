mod metadata;
mod snapshots;

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use anyhow::ensure;
use metadata::ReviewMetadataInput;
use metadata::populate_review_metadata;
use serde_json::Value;
use serde_json::json;
use snapshots::collect_paths_and_snapshots;

use crate::review::AUX;
use crate::review::Options;
use crate::review::SCENES;
use crate::review::corpus;
use crate::review::documents;
use crate::review::field;
use crate::review::git;
use crate::review::hash;
use crate::review::key;
use crate::review::layout;
use crate::review::model::Scene;
use crate::review::model::translation;
use crate::review::now;
use crate::review::parse_rows;
use crate::review::progress;
use crate::review::proposals;
use crate::review::render;
use crate::review::storage;
use crate::review::storage::Store;
use crate::review::storage::optional;
use crate::review::token;
use crate::review::workflow::Review;
use crate::review::workflow::safe_path;
use crate::review::workflow::view::view;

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
        let mut starts = BTreeMap::new();
        let mut first = 1;
        if root.join(SCENES).is_dir() {
            for file in crate::scene_files(&root.join(SCENES)).map_err(anyhow::Error::msg)? {
                let id = file.file_stem().unwrap().to_str().unwrap();
                let path = safe_path(root, &format!("{SCENES}/{id}.jsonl"))?;
                let count = std::fs::read_to_string(path)?
                    .lines()
                    .filter(|l| !l.trim().is_empty())
                    .count();
                starts.insert(id.to_owned(), (first, count));
                first += count;
            }
        }
        let stages: BTreeMap<_, _> = docs
            .scenes
            .keys()
            .map(|&id| (format!("s{id}"), docs.stage(id).to_owned()))
            .collect();
        let mut scenes = BTreeMap::new();
        let mut views = vec![];
        let mut total = 0;
        let full = opt.full || opt.paths.iter().any(|p| p == SCENES);
        if aux {
            docs.link_choices();
        }
        for (index, path) in paths.iter().enumerate() {
            let file = safe_path(root, path)?;
            let id = file
                .file_stem()
                .and_then(|s| s.to_str())
                .context("invalid filename")?
                .to_owned();
            progress::tick(
                index,
                paths.len(),
                format!("analyzing manuscript {id} · {total} changes accumulated"),
            );
            let data = optional(&file)?;
            let digest = data.as_deref().map(hash);
            let original = store.original(&id, path, data)?;
            let rows = |rev: &str| parse_rows(snapshots[rev].get(path).map_or(&[], Vec::as_slice), path);
            let base_rows = rows(&base)?;
            let work = parse_rows(original.as_deref().unwrap_or_default(), path)?;
            if work.is_empty() && base_rows.is_empty() {
                continue;
            }
            let reference = |suffix: &str, field_name: &str| -> Result<_> {
                let source = file.with_extension(suffix);
                let rows = parse_rows(&optional(&source)?.unwrap_or_default(), &source.display().to_string())?;
                Ok(field(
                    rows,
                    if matches!(id.as_str(), "choices" | "literals") {
                        "text"
                    } else {
                        field_name
                    },
                ))
            };
            let jp_name = proposals::reference_name(path, ".jp.jsonl");
            let jp_field = if matches!(id.as_str(), "choices" | "literals") {
                "text"
            } else {
                "japanese"
            };
            let jp_bytes = optional(&file.with_extension("jp.jsonl"))?;
            let jp = field(parse_rows(jp_bytes.as_deref().unwrap_or_default(), &jp_name)?, jp_field);
            let human = reference("human.jsonl", "human")?;
            let empty = documents::SceneInfo::default();
            let meta = id
                .strip_prefix('s')
                .and_then(|s| docs.scenes.get(&s.parse().ok()?))
                .unwrap_or(&empty);
            let first = starts
                .get(&id)
                .filter(|(_, n)| *n == work.len())
                .map(|(first, _)| *first);
            let mut scene = Scene {
                offers: None,
                id: id.clone(),
                path: path.clone(),
                original,
                digest,
                base: if proposal.is_some() { vec![] } else { base_rows.clone() },
                work,
                head: rows(&head)?,
                remote: None,
                jp,
                h: meta.h,
                pairs: BTreeMap::new(),
            };
            scene.index();
            if let Some(oid) = proposal {
                let remote = rows(oid)?;
                let old_jp =
                    proposals::japanese(&snapshots[&base], &jp_name, jp_field, jp_bytes.as_deref(), &scene.jp)?;
                let remote_jp =
                    proposals::japanese(&snapshots[oid], &jp_name, jp_field, jp_bytes.as_deref(), &scene.jp)?;
                scene.offers = Some(proposals::compare(
                    &scene,
                    &base_rows,
                    &remote,
                    &old_jp,
                    &remote_jp,
                    &mut skipped,
                ));
                scene.remote = Some(remote);
            }
            let data = view(&scene, &docs, meta, first, &human)?;
            let changes = data["changeCount"].as_u64().unwrap();
            if changes == 0
                && !AUX.contains(&path.as_str())
                && !(full
                    && (matches!(id.as_str(), "choices" | "literals")
                        || id.starts_with('s') && id[1..].parse::<u32>().is_ok()))
            {
                continue;
            }
            total += changes;
            store.record(&scene)?;
            ensure!(scenes.insert(id.clone(), scene).is_none(), "duplicate scene ID {id}");
            views.push(data);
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
            let mut route_rows = Vec::new();
            for (sid_key, scene) in &scenes {
                if let Some(num) = sid_key.strip_prefix('s').and_then(|v| v.parse::<u32>().ok()) {
                    let _ = num;
                    for r in &scene.work {
                        route_rows.push(serde_json::json!({"key": crate::review::key(r)}));
                    }
                }
            }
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
