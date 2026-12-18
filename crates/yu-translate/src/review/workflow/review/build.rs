use super::*;

impl Review {
    pub fn build(opt: Options, last: Option<&Value>) -> Result<Self> {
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
        let mut skipped = vec![];
        let mut paths = git::paths(&opt, &base)?;
        paths.extend(store.paths());
        let aux = opt
            .paths
            .iter()
            .chain(&paths)
            .any(|s| AUX.contains(&s.as_str()));
        if aux {
            paths.extend(AUX.map(str::to_owned));
        }
        if opt.pr.is_some() {
            paths.retain(|p| proposals::manuscript(p));
        }
        paths.sort();
        paths.dedup();
        let dirs: BTreeSet<_> = paths
            .iter()
            .filter_map(|p| Path::new(p).parent()?.to_str())
            .map(|p| if p.is_empty() { "." } else { p })
            .collect();
        let dirs: Vec<_> = dirs.into_iter().collect();
        let mut snapshots = BTreeMap::new();
        if !dirs.is_empty() {
            for rev in [head.as_str(), base.as_str()].into_iter().chain(proposal) {
                if !snapshots.contains_key(rev) {
                    progress::stage(format!(
                        "reading Git snapshot · {} · {} files",
                        if rev == head {
                            "HEAD"
                        } else if rev == base {
                            "base"
                        } else {
                            "PR"
                        },
                        paths.len()
                    ));
                    snapshots.insert(rev.to_owned(), git::snapshot(root, rev, &dirs)?);
                }
            }
        }
        progress::stage("parsing review contracts");
        let mut docs = match &opt.partial_contracts {
            Some(fallback) => documents::Index::load_partial(root, fallback)?,
            None => documents::Index::load(root)?,
        };
        docs.contract
            .load_bindings(&root.join("switch/assets/translate"))?;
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
            let rows =
                |rev: &str| parse_rows(snapshots[rev].get(path).map_or(&[], Vec::as_slice), path);
            let base_rows = rows(&base)?;
            let work = parse_rows(original.as_deref().unwrap_or_default(), path)?;
            if work.is_empty() && base_rows.is_empty() {
                continue;
            }
            let reference = |suffix: &str, field_name: &str| -> Result<_> {
                let source = file.with_extension(suffix);
                let rows = parse_rows(
                    &optional(&source)?.unwrap_or_default(),
                    &source.display().to_string(),
                )?;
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
            let jp = field(
                parse_rows(jp_bytes.as_deref().unwrap_or_default(), &jp_name)?,
                jp_field,
            );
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
                base: if proposal.is_some() {
                    vec![]
                } else {
                    base_rows.clone()
                },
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
                let old_jp = proposals::japanese(
                    &snapshots[&base],
                    &jp_name,
                    jp_field,
                    jp_bytes.as_deref(),
                    &scene.jp,
                )?;
                let remote_jp = proposals::japanese(
                    &snapshots[oid],
                    &jp_name,
                    jp_field,
                    jp_bytes.as_deref(),
                    &scene.jp,
                )?;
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
            ensure!(
                scenes.insert(id.clone(), scene).is_none(),
                "duplicate scene ID {id}"
            );
            views.push(data);
        }
        let literal_translations: BTreeMap<String, String> = scenes
            .get("literals")
            .map(|scene| {
                scene
                    .work
                    .iter()
                    .filter_map(|row| Some((key(row).to_owned(), translation(row)?.to_owned())))
                    .collect()
            })
            .unwrap_or_default();
        let address_forms =
            layout::addresses(&opt.project, &literal_translations).unwrap_or_else(|e| {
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
            scenes
                .keys()
                .filter_map(|id| id.strip_prefix('s')?.parse().ok()),
        )
        .unwrap_or_else(|e| {
            eprintln!("failed to read script interpolation: {e}");
            Value::Null
        });
        if slots.is_null() {
            eprintln!(
                "script address interpolation not loaded; preview shows manuscript text only"
            );
        }
        let pipeline = std::fs::read(opt.project.join("switch/assets/translate/metadata.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .map(|meta| meta["meta"]["text_pipeline"].clone())
            .unwrap_or(Value::Null);
        let mut public = json!({"schema":1,"full":full,"startFull":opt.full||total==0,"reviewId":id,"title":"Euphoria 译文审校","headCommit":head,"base":opt.base,"baseCommit":base,"generatedAt":now()?,"stages":stages,"terms":docs.catalog.terms(),"slots":slots,"addresses":address_forms,"textPipeline":pipeline,"engineLayout":true});
        public["routes"] = json!(docs
            .scenes
            .keys()
            .map(|&id| (format!("s{id}"), docs.route(id)))
            .collect::<BTreeMap<_, _>>());
        public["constraints"] = docs.metadata();
        let mut related = BTreeMap::<&str, BTreeSet<&str>>::new();
        for row in corpus
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| !r[2].is_null())
        {
            for group in docs.catalog.groups(row[1].as_str().unwrap()) {
                related
                    .entry(group)
                    .or_default()
                    .insert(row[0].as_str().unwrap());
            }
        }
        for scene in scenes.values() {
            for (key, jp) in &scene.jp {
                for group in docs.catalog.groups(jp) {
                    related.entry(group).or_default().insert(key);
                }
            }
        }
        let mut sites = BTreeMap::new();
        for scene in scenes.values() {
            for (k, jp) in &scene.jp {
                if k.starts_with("word:") {
                    if let Some(name) = docs.contract.bindings.expected(k, jp) {
                        sites
                            .entry(name)
                            .or_insert_with(|| docs.contract.bindings.sites(jp));
                    }
                }
            }
        }
        for (target, origins) in &docs.catalog.landings {
            for (k, _) in origins {
                public["landings"][k] = json!(target);
            }
        }
        public["nameSites"] = json!(sites);
        public["sceneLinks"] = json!(docs.links);
        public["related"] = json!(related);
        let current = corpus
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .filter_map(|(i, r)| Some((r[0].as_str()?, (i, r[2].as_str()?))))
            .collect();
        public["exampleWarnings"] = json!(docs.examples_check(&current).1);
        public["corpus"] = corpus;
        public["scenes"] = Value::Array(views);
        if let Some(pr) = &opt.pr {
            public["pr"] = pr.info.clone();
            public["pr"]["skipped"] = json!(skipped);
            let mut counts = BTreeMap::<&str, usize>::new();
            for offer in scenes
                .values()
                .filter_map(|s| s.offers.as_ref())
                .flat_map(|offers| offers.values())
            {
                *counts
                    .entry(offer.detail["status"].as_str().unwrap())
                    .or_default() += 1;
            }
            println!(
                "PR #{} · {} · {counts:?}",
                pr.info["number"],
                opt.target.name()
            );
            public["pr"]["counts"] = json!(counts);
        }
        if let Some(result) = last {
            public["lastCommit"] = json!({
                "hash": result["commit"],
                "local": result["localCommit"],
                "source": result["sourceCommit"],
                "message": result["message"],
                "url": result["commitUrl"],
                "target": result["target"],
            });
        }
        progress::stage("restoring session progress");
        store.restore(&mut public, &docs, &scenes)?;
        progress::stage("rendering page");
        let page = render::html(&public)?;
        storage::write(&opt.output, Some(&page))?;
        let took = progress::seconds()
            .map(|secs| format!(" (took {secs:.1}s)"))
            .unwrap_or_default();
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
