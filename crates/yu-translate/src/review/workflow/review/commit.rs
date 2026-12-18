use super::*;

impl Review {
    pub(crate) fn snapshot(&self, scene: &Scene) -> Result<(PathBuf, Option<Vec<u8>>)> {
        let path = safe_path(&self.opt.root, &scene.path)?;
        let bytes = optional(&path)?;
        ensure!(
            bytes.as_deref().map(hash) == scene.digest,
            "{} changed after generation; regenerate the review page",
            scene.path
        );
        Ok((path, bytes))
    }

    pub fn check_replays(&self, choices: &Choices) -> Result<()> {
        self.check_groups(choices, true, self.opt.target)
    }

    pub(crate) fn check_groups(
        &self,
        choices: &Choices,
        committing: bool,
        target: Target,
    ) -> Result<()> {
        fn owner(k: &str) -> Option<&str> {
            match k.split(':').next()? {
                "choice" => Some("choices"),
                "literal" => Some("literals"),
                _ => k.split(':').nth(1),
            }
        }
        for (landing, origins) in &self.docs.catalog.landings {
            let sid = owner(landing).context("missing cross-entry scene number")?;
            let Some(group) = choices.get(sid) else {
                continue;
            };
            if !group.contains_key(landing) && !origins.iter().any(|(k, _)| group.contains_key(k)) {
                continue;
            }
            let scene = self.scene(sid)?;
            let rows = if committing {
                Self::merged_target(scene, group, target)?
            } else {
                scene.merged(group, false)?
            };
            let get = |k: &str| {
                rows.iter()
                    .find(|r| key(r) == k)
                    .with_context(|| format!("cross-entry translation missing {k}"))
            };
            let row = get(landing)?;
            for (k, _) in origins {
                ensure!(
                    row["line"].is_u64() && row["line"] == get(k)?["line"],
                    "{k} → {landing} cross-entry line numbers differ"
                );
            }
            self.docs.catalog.enforce(
                landing,
                scene.jp.get(landing).map_or("", String::as_str),
                translation(row).unwrap_or_default(),
            )?;
        }
        let mut cache = BTreeMap::new();
        for link in self.docs.links.iter().filter(|g| g.exact) {
            let selected = |k: &str| choices.get(owner(k)?).and_then(|c| c.get(k));
            let aux = link.doc.starts_with("choice:");
            if !committing && !aux && self.opt.pr.is_none() {
                continue;
            }
            if !link.keys.iter().any(|k| {
                selected(k).is_some()
                    || !committing
                        && self
                            .store
                            .applied
                            .get(owner(k).unwrap())
                            .is_some_and(|m| m.contains_key(k))
            }) {
                continue;
            }
            let mut texts = BTreeSet::new();
            for k in &link.keys {
                let sid = owner(k).context("missing scene number")?;
                let text = if let Some(choice) = selected(k) {
                    self.scene(sid)?
                        .resolve(k, choice)?
                        .as_ref()
                        .and_then(translation)
                        .map(str::to_owned)
                } else if let Some(scene) = self.scenes.get(sid) {
                    if aux || self.opt.pr.is_some() {
                        self.snapshot(scene)?;
                    }
                    let source = if committing && target == Target::Source {
                        scene
                            .remote
                            .as_ref()
                            .context("PR source snapshot required")?
                    } else if committing {
                        &scene.head
                    } else {
                        &scene.work
                    };
                    source
                        .iter()
                        .find(|r| key(r) == k)
                        .and_then(translation)
                        .map(str::to_owned)
                } else {
                    if !cache.contains_key(sid) {
                        let path = format!("{SCENES}/{sid}.jsonl");
                        let bytes = if !committing {
                            std::fs::read(safe_path(&self.opt.root, &path)?)?
                        } else {
                            let rev = if target == Target::Source {
                                self.opt.pr.as_ref().unwrap().info["headRefOid"]
                                    .as_str()
                                    .unwrap()
                            } else {
                                &self.head
                            };
                            git::bytes(&self.opt.root, &["show", &format!("{rev}:{path}")])?
                        };
                        cache.insert(sid, field(parse_rows(&bytes, &path)?, "translation"));
                    }
                    cache[sid].get(k).cloned()
                };
                texts
                    .insert(text.with_context(|| format!("{} missing linked body {k}", link.doc))?);
            }
            ensure!(
                texts.len() == 1,
                "{} · {} must match exactly: {}",
                link.doc,
                link.title,
                link.keys.join("、")
            );
        }
        Ok(())
    }

    pub(crate) fn prepare_commit(
        &self,
        choices: &Choices,
        target: Target,
    ) -> Result<(Choices, BTreeMap<String, Vec<u8>>)> {
        let effective = self.effective(choices.clone(), true, target)?;
        let mut files = BTreeMap::new();
        for (sid, selected) in &effective {
            let scene = self.scene(sid)?;
            self.snapshot(scene)?;
            for (key, choice) in selected {
                if let Some(row) = scene.resolve(key, choice)? {
                    let text = translation(&row).unwrap_or("");
                    self.docs.contract.enforce(
                        key,
                        scene.jp.get(key).map_or("", String::as_str),
                        text,
                    )?;
                    self.docs.catalog.enforce(
                        key,
                        scene.jp.get(key).map_or("", String::as_str),
                        text,
                    )?;
                } else {
                    ensure!(
                        self.docs
                            .contract
                            .bindings
                            .expected(key, scene.jp.get(key).map_or("", String::as_str))
                            .is_none(),
                        "cannot delete name-tag binding {key}"
                    );
                }
            }
            let rows = Self::merged_target(scene, selected, target)?;
            let head = if target == Target::Source {
                scene
                    .remote
                    .as_ref()
                    .context("PR source snapshot required")?
            } else {
                &scene.head
            };
            if rows != *head {
                files.insert(scene.path.clone(), storage::serialize(&rows));
            }
        }
        if !files.is_empty() {
            self.store.verify_reviewed(&effective)?;
            self.check_groups(&effective, true, target)?;
        }
        Ok((effective, files))
    }

    pub(crate) fn commit(&mut self, p: &Value, choices: Choices) -> Result<Value> {
        self.sync_head()?;
        let target = Target::from_payload(p, self.opt.target)?;
        ensure!(
            target != Target::Feedback,
            "feedback mode does not allow committing manuscripts"
        );
        ensure!(
            self.opt.pr.is_some() || target == Target::Local,
            "unknown commit target"
        );
        if let Some(pr) = &self.opt.pr {
            if matches!(target, Target::Local | Target::Sync) {
                let branch = git::text(
                    &self.opt.root,
                    &["symbolic-ref", "--quiet", "--short", "HEAD"],
                )
                .context("switch away from detached HEAD before committing to main")?;
                ensure!(
                    branch
                        == pr.info["baseRefName"]
                            .as_str()
                            .context("missing PR base branch")?,
                    "switch to {} before committing to main; currently on {branch}",
                    pr.info["baseRefName"].as_str().unwrap()
                );
            }
        }
        let msg = p["message"].as_str().unwrap_or_default().trim();
        ensure!(
            !msg.is_empty() && msg.chars().count() <= 200 && !msg.contains('\0'),
            "commit message must be 1–200 characters"
        );
        let applied = choices.clone();
        let (local_choices, mut local_files) = if matches!(target, Target::Local | Target::Sync) {
            self.prepare_commit(&choices, Target::Local)?
        } else {
            (Choices::new(), BTreeMap::new())
        };
        if matches!(target, Target::Local | Target::Sync) {
            local_files.extend(docs_translate_changes(&self.opt.root)?);
        }
        let (source_choices, source_files) = if matches!(target, Target::Source | Target::Sync) {
            self.prepare_commit(&choices, Target::Source)?
        } else {
            (Choices::new(), BTreeMap::new())
        };
        ensure!(
            !local_files.is_empty() || !source_files.is_empty(),
            "selected entries match current commit; nothing to commit"
        );
        if !local_files.is_empty() {
            self.check_groups(&applied, false, Target::Local)?;
            if self.opt.pr.is_some() {
                for path in local_files.keys() {
                    ensure!(
                        git::bytes(
                            &self.opt.root,
                            &["diff", "--cached", "--name-only", "--", path]
                        )?
                        .is_empty(),
                        "{path} already has staged content; resolve it first"
                    );
                }
            }
        }
        let pr_staged = if !source_files.is_empty() {
            let pr_parent = self.opt.pr.as_ref().context("PR required")?.info["headRefOid"]
                .as_str()
                .context("missing PR HEAD")?;
            Some(git::stage(&self.opt.root, pr_parent, &source_files)?)
        } else {
            None
        };
        let local_staged = if !local_files.is_empty() {
            Some(git::stage(&self.opt.root, &self.head, &local_files)?)
        } else {
            None
        };
        let mut source_commit: Option<String> = None;
        let mut source_url: Option<String> = None;
        if let Some(staged) = pr_staged {
            let pr = self.opt.pr.as_mut().unwrap();
            let pr_parent = pr.info["headRefOid"]
                .as_str()
                .context("missing PR HEAD")?
                .to_owned();
            let id = staged.write(&self.opt.root, &pr_parent, msg)?;
            let refspec = format!("{id}:refs/heads/{}", pr.branch);
            git::text(&self.opt.root, &["push", "--", &pr.url, &refspec]).with_context(|| {
                format!("push failed for commit {id}; check remote revision and permissions")
            })?;
            pr.info["headRefOid"] = json!(id);
            source_url = Some(format!("{}/commit/{id}", pr.url.trim_end_matches(".git")));
            source_commit = Some(id);
        }
        let mut local_commit: Option<String> = None;
        if let Some(staged) = local_staged {
            let previous = self.store.applied.clone();
            if let Err(err) = self.apply(applied, false) {
                if let Some(pr_id) = &source_commit {
                    let _ = self.rebuild(false);
                    return Err(err.context(format!(
                        "PR branch {pr_id} was pushed, but local worktree write failed"
                    )));
                }
                return Err(err);
            }
            match staged.commit(&self.opt.root, &self.head, msg, &local_files) {
                Ok(id) => local_commit = Some(id),
                Err(err) => {
                    if git::head(&self.opt.root)? == self.head {
                        let _ = self.apply(previous, false);
                    }
                    if let Some(pr_id) = &source_commit {
                        let _ = self.rebuild(false);
                        return Err(err.context(format!(
                            "PR branch {pr_id} was pushed, but local main commit failed"
                        )));
                    }
                    return Err(err);
                }
            }
        }
        let mut committed = BTreeSet::new();
        if local_commit.is_some() {
            committed.extend(local_choices.values().flat_map(|g| g.keys().cloned()));
        }
        if source_commit.is_some() {
            committed.extend(source_choices.values().flat_map(|g| g.keys().cloned()));
        }
        let new_head = local_commit.as_deref().unwrap_or(&self.head);
        let new_pr_head = self
            .opt
            .pr
            .as_ref()
            .and_then(|pr| pr.info["headRefOid"].as_str());
        self.store
            .consume_committed(&committed, new_head, new_pr_head)?;
        let primary = local_commit
            .as_deref()
            .or(source_commit.as_deref())
            .unwrap_or_default();
        let mut result = json!({
            "commit": primary,
            "localCommit": local_commit,
            "sourceCommit": source_commit,
            "message": msg,
            "target": target.name(),
        });
        if let Some(url) = source_url {
            result["commitUrl"] = json!(url);
        }
        progress::begin("rebuilding after commit");
        match Self::build(self.opt.clone(), Some(&result)) {
            Ok(next) => {
                result["regenerated"] = json!(true);
                result["reviewId"] = json!(next.id);
                *self = next;
            }
            Err(error) => {
                result["regenerated"] = json!(false);
                result["regenerationError"] = json!(error.to_string());
            }
        }
        Ok(result)
    }

    pub fn dispatch(&mut self, route: &str, p: Value) -> Result<Value> {
        if route == "refresh" {
            if p["reviewId"] == self.id
                && p.get("state").is_some_and(Value::is_object)
                && p.get("preferences").is_some_and(Value::is_object)
                && p.get("revision")
                    .is_none_or(|rev| *rev == self.store.revision)
            {
                let _ = self.store.save(&self.head, &self.scenes, Some(&p));
            }
            self.rebuild(true)?;
            return Ok(json!({"regenerated": true, "reviewId": self.id}));
        }
        ensure!(
            p["reviewId"] == self.id,
            "review session updated; refresh the page"
        );
        if let Some(old) = p.get("previous") {
            ensure!(
                *old == json!(self.store.applied),
                "writeback record changed; refresh the page"
            );
        }
        if matches!(route, "apply" | "commit" | "session" | "finish") && p.get("revision").is_some()
        {
            ensure!(
                p["revision"] == self.store.revision,
                "progress was updated in another page; refresh the page"
            );
        }
        if let Some(pr) = &self.opt.pr {
            match route {
                "feedback" => {
                    ensure!(
                        self.opt.target == Target::Feedback,
                        "must use --target feedback"
                    );
                    return proposals::feedback(&self.opt.root, pr, &p);
                }
                "finish" => bail!("review entries individually in PR mode"),
                "apply" | "commit" => {
                    ensure!(
                        self.opt.target != Target::Feedback,
                        "feedback mode does not allow writing manuscripts"
                    );
                    if route == "apply" {
                        ensure!(
                            matches!(self.opt.target, Target::Local | Target::Sync),
                            "current PR target does not allow worktree writeback"
                        );
                    } else {
                        ensure!(
                            Target::from_payload(&p, self.opt.target)? != Target::Feedback,
                            "feedback mode does not allow committing manuscripts"
                        );
                    }
                    proposals::current(&self.opt.root, pr)?;
                }
                _ => (),
            }
        }
        let choices = || {
            serde_json::from_value::<Choices>(p["choices"].clone()).context("invalid review choice")
        };
        match route {
            "check" => self.check(&p),
            "check-related" => {
                let rows = p["rows"].as_array().context("missing linked translation")?;
                ensure!(!rows.is_empty(), "no entries selected");
                let mut checked = BTreeMap::new();
                for row in rows {
                    let result = self.check(row)?;
                    let k = row["key"].as_str().context("missing key")?;
                    ensure!(checked.insert(k, result).is_none(), "duplicate entry {k}");
                }
                Ok(json!(checked))
            }
            "layout" => layout::preview(&p),
            "layout-check" => layout::audit(&self.opt.project, &p),
            "notebook" => self.store.save_book(&p),
            "session" => {
                if self.stale_reason(false)?.is_none() {
                    self.adopt_head()?;
                }
                self.store.save(&self.head, &self.scenes, Some(&p))?;
                Ok(json!({"revision":self.store.revision}))
            }
            "preview" => self.preview(&choices()?, Target::from_payload(&p, self.opt.target)?),
            "finish" => self.finish(&p, choices()?),
            "apply" => self.apply(choices()?, true),
            "commit" => self.commit(&p, choices()?),
            _ => bail!("endpoint not found"),
        }
    }
}
