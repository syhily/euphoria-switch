use super::model::*;
use super::storage::{self, optional, Store};
use super::*;
use std::collections::BTreeSet;
use std::path::{Component, Path};

pub struct Review {
    pub opt: Options,
    pub page: Vec<u8>,
    pub id: String,
    pub head: String,
    pub base: String,
    pub scenes: BTreeMap<String, Scene>,
    pub docs: documents::Index,
    pub store: Store,
}

fn safe_path(root: &Path, path: &str) -> Result<PathBuf> {
    let mut p = root.to_owned();
    for c in Path::new(path).components() {
        ensure!(matches!(c, Component::Normal(_)), "路径超出仓库");
        p.push(c);
        ensure!(!p.is_symlink(), "不允许经符号链接写入 {path}");
    }
    Ok(p)
}

fn view(
    scene: &Scene,
    docs: &documents::Index,
    meta: &documents::SceneInfo,
    first: Option<usize>,
    human: &BTreeMap<String, String>,
) -> Result<Value> {
    let sid = &scene.id;
    let num = sid.trim_start_matches('s').parse().unwrap_or(0);
    let heads: BTreeMap<_, _> = scene
        .head
        .iter()
        .map(|row| (key(row), translation(row)))
        .collect();
    let remote_heads: BTreeMap<_, _> = scene
        .remote
        .iter()
        .flatten()
        .map(|row| (key(row), translation(row)))
        .collect();
    let sample = scene
        .work
        .iter()
        .find(|r| key(r) == meta.sample_key)
        .and_then(translation)
        .unwrap_or("")
        .chars()
        .take(52)
        .collect::<String>();
    let addresses = docs.addresses(&scene.work, &scene.jp);
    let mut spoken = BTreeSet::new();
    let mut line = None;
    let mut characters = Vec::new();
    let mut entries = vec![];
    let mut count = 0;
    let mut summary = json!({"introduced":0,"fixed":0,"both":0,"review":0,"reference":0});
    for row in scene.work.iter().chain(
        scene
            .base
            .iter()
            .filter(|row| scene.pairs[key(row)].1.is_none()),
    ) {
        let k = key(row);
        let (a, b) = scene.pair(k)?;
        let old = a.and_then(translation);
        let new = b.and_then(translation);
        let offer = scene.offers.as_ref().and_then(|m| m.get(k));
        let changed = old != new || offer.is_some_and(|o| o.blocked);
        if changed {
            count += 1;
        }
        let this_line = row["line"].as_u64();
        if this_line.is_none() || this_line != line || b.is_none() {
            characters = docs.speaker_names(scene.jp.get(k).map_or("", String::as_str));
            if characters.is_empty() {
                characters = docs.speaker_names(new.or(old).unwrap_or(""));
            }
            spoken.extend(characters.iter().copied());
        }
        line = this_line;
        let cards = docs.cards(scene, k, old, new, true);
        for card in &cards {
            let label = card["status"].as_str().unwrap();
            summary[label] = json!(summary[label].as_u64().unwrap_or(0) + 1);
        }
        let status = ["introduced", "both", "fixed", "review", "reference"]
            .into_iter()
            .find(|&s| cards.iter().any(|c| c["status"] == s));
        // The scene index counts JSONL records. Several records can share a script line.
        let global_line = first
            .zip(scene.pairs[k].1)
            .map(|(start, index)| start + index);
        // Cards and the diff move in: assembling them inside `json!` would copy every tree.
        let mut entry = json!({
            "key": k, "pc": row["pc"], "line": row["line"], "globalLine": global_line,
            "proposal":offer.map(|o|&o.detail),"before": old, "after": new, "head": heads.get(k), "remoteHead": remote_heads.get(k), "changed": changed,
            "japanese": scene.jp.get(k).map_or("",String::as_str), "human":human.get(k),
            "addresses":addresses.get(k),"binding":docs.contract.bindings.expected(k,scene.jp.get(k).map_or("",String::as_str)),
            "characters":characters, "constraintStatus": status
        });
        entry["diff"] = diff(old, new);
        entry["constraints"] = Value::Array(cards);
        entries.push(entry);
    }
    let blocks:Vec<Value>=entries.chunks(25).enumerate().map(|(i,chunk)|json!({"id":format!("block-{}",i+1),"number":i+1,"startIndex":25*i,"endIndex":25*i+chunk.len()-1,"startKey":chunk[0]["key"],"endKey":chunk.last().unwrap()["key"],"changedCount":chunk.iter().filter(|e|e["changed"]==true).count()})).collect();
    let mut view = json!({
        "id":sid,"path":scene.path,"segment":meta.segment,"stage":docs.stage(num),"route":docs.route(num),
        "hLines":scene.h,"hReview":scene.h>0 || docs.has_guide(num,"key"),
        "emotional":docs.emotional(num) && scene.h==0 && !docs.has_guide(num,"key"),
        "speakers":&meta.speakers,"sample":sample,"sampleKey":meta.sample_key,"changeCount":count,"constraintSummary":summary,
        "guides":docs.guides(num),"decisionGuides":docs.references(sid),"voiceGuides":docs.voices(&meta.speakers, sid, &spoken),"blocks":blocks
    });
    view["entries"] = Value::Array(entries);
    Ok(view)
}

impl Review {
    pub fn build(opt: Options, last: Option<&Value>) -> Result<Self> {
        let root = &opt.root;
        progress::stage("读取 HEAD 与会话");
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
            .map(|pr| pr.info["headRefOid"].as_str().context("缺少 PR HEAD"))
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
                        "读取 Git 快照 · {} · {} 个文件",
                        if rev == head {
                            "HEAD"
                        } else if rev == base {
                            "基准"
                        } else {
                            "PR"
                        },
                        paths.len()
                    ));
                    snapshots.insert(rev.to_owned(), git::snapshot(root, rev, &dirs)?);
                }
            }
        }
        progress::stage("解析审校契约");
        let mut docs = documents::Index::load(root)?;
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
                .context("无效文件名")?
                .to_owned();
            progress::tick(
                index,
                paths.len(),
                format!("分析译稿 {id} · 已累计 {total} 处变更"),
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
                "场景 ID 重复 {id}"
            );
            views.push(data);
        }
        if views.is_empty() && last.is_none() {
            bail!("指定路径没有可审校的场景，请尝试 --full");
        }
        progress::tick(
            paths.len(),
            paths.len(),
            format!(
                "分析译稿完成 · 载入 {} 个场景 · {total} 处变更",
                scenes.len()
            ),
        );
        let id = token()?;
        progress::stage("建立译例库");
        let corpus = if dirs.is_empty() {
            json!([])
        } else {
            corpus::load(root, &dirs, &head, &base, &snapshots, &docs)?
        };
        progress::stage("读取脚本称呼插值");
        let slots = layout::slots(
            &opt.project,
            scenes
                .keys()
                .filter_map(|id| id.strip_prefix('s')?.parse().ok()),
        )
        .unwrap_or_else(|e| {
            eprintln!("脚本插值读取失败: {e}");
            Value::Null
        });
        if slots.is_null() {
            eprintln!("未加载脚本称呼插值，预览仅显示稿件正文");
        }
        let mut public = json!({"schema":1,"full":full,"startFull":opt.full||total==0,"reviewId":id,"title":"Euphoria 译文审校","headCommit":head,"base":opt.base,"baseCommit":base,"generatedAt":now()?,"stages":stages,"terms":docs.catalog.terms(),"slots":slots,"engineLayout":true});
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
        progress::stage("恢复会话进度");
        store.restore(&mut public, &docs, &scenes)?;
        progress::stage("渲染页面");
        let page = render::html(&public)?;
        storage::write(&opt.output, Some(&page))?;
        let took = progress::seconds()
            .map(|secs| format!("（用时 {secs:.1}s）"))
            .unwrap_or_default();
        println!(
            "已生成 {} 个场景、{total} 处变更{took}: {}",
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

struct Update {
    id: String,
    path: PathBuf,
    before: Option<Vec<u8>>,
    after: Option<Vec<u8>>,
}

impl Review {
    /// What an open page no longer shows: a HEAD that moved the manuscripts or contracts, edited
    /// contracts, or — only where files are read anyway — reviewed files changed on disk.
    fn stale_reason(&self, deep: bool) -> Result<Option<String>> {
        let now = git::head(&self.opt.root)?;
        if now != self.head && git::touched_review(&self.opt.root, &self.head, &now)? {
            return Ok(Some("HEAD 已变动且涉及译稿或契约".into()));
        }
        if self.docs.files_changed(&self.opt.root)? {
            return Ok(Some("契约、角色表或绑定已更新".into()));
        }
        if deep {
            for scene in self.scenes.values() {
                let bytes = optional(&safe_path(&self.opt.root, &scene.path)?)?;
                if bytes.as_deref().map(hash) != scene.digest {
                    return Ok(Some(format!("{} 已在生成后发生变化", scene.path)));
                }
            }
        }
        Ok(None)
    }
    fn adopt_head(&mut self) -> Result<()> {
        let now = git::head(&self.opt.root)?;
        if now != self.head {
            let previous = std::mem::replace(&mut self.head, now.clone());
            if self.opt.pr.is_none() && self.base == previous {
                self.base = now.clone();
            }
            self.store.moved(&now);
        }
        Ok(())
    }
    /// Follow a HEAD that only moved outside the manuscripts; anything else refreshes the page.
    fn sync_head(&mut self) -> Result<()> {
        if let Some(reason) = self.stale_reason(false)? {
            bail!("{reason}，页面将自动刷新");
        }
        self.adopt_head()
    }
    /// Serve the page against the repository as it is now.
    pub fn refresh_if_stale(&mut self) -> Result<bool> {
        if self.stale_reason(true)?.is_some() {
            self.rebuild(false)?;
            return Ok(true);
        }
        self.adopt_head()?;
        Ok(false)
    }
    fn rebuild(&mut self, fetch_pr: bool) -> Result<()> {
        progress::begin("刷新");
        let mut opt = self.opt.clone();
        if fetch_pr && opt.pr.is_some() {
            progress::stage("读取 PR 最新状态");
            proposals::refresh(&mut opt)?;
        }
        *self = Self::build(opt, None)?;
        Ok(())
    }
    fn scene(&self, sid: &str) -> Result<&Scene> {
        self.scenes
            .get(sid)
            .with_context(|| format!("未知场景 {sid}"))
    }
    fn check(&self, p: &Value) -> Result<Value> {
        let scene = self.scene(p["scene"].as_str().context("缺少场景")?)?;
        let k = p["key"].as_str().context("缺少条目")?;
        let before = scene.pair(k)?.0.and_then(translation);
        let text = p["text"].as_str().context("缺少译文")?;
        Ok(json!({"cards":self.docs.cards(scene,k,before,Some(text),false)}))
    }
    fn snapshot(&self, scene: &Scene) -> Result<(PathBuf, Option<Vec<u8>>)> {
        let path = safe_path(&self.opt.root, &scene.path)?;
        let bytes = optional(&path)?;
        ensure!(
            bytes.as_deref().map(hash) == scene.digest,
            "{} 已在生成后发生变化，请重新生成审校页",
            scene.path
        );
        Ok((path, bytes))
    }
    fn effective(&self, mut choices: Choices, commit: bool, target: Target) -> Result<Choices> {
        if self.opt.pr.is_none() {
            return Ok(choices);
        }
        ensure!(target != Target::Feedback, "反馈模式不允许写入译稿");
        for (sid, group) in &mut choices {
            let scene = self.scene(sid)?;
            for (k, c) in group.iter() {
                let row = scene.resolve(k, c)?.context("PR 不允许删除条目")?;
                if target == Target::Source {
                    ensure!(
                        scene
                            .remote
                            .as_ref()
                            .is_some_and(|rows| rows.iter().any(|r| key(r) == k))
                            && !scene
                                .offers
                                .as_ref()
                                .and_then(|m| m.get(k))
                                .is_some_and(|o| o.blocked),
                        "{k} 来源结构或原文不同，无法推送"
                    );
                }
                if !commit && !matches!(c, Choice::Pick(Base::Old)) {
                    let jp = scene.jp.get(k).context("缺少日文原文")?;
                    let text = translation(&row).context("缺少译文")?;
                    self.docs.contract.enforce(k, jp, text)?;
                    self.docs.catalog.enforce(k, jp, text)?;
                }
            }
            if commit {
                group.retain(|_, c| {
                    !matches!(
                        (target, c),
                        (Target::Local, Choice::Pick(Base::Old))
                            | (Target::Source, Choice::Pick(Base::New))
                    )
                });
            }
        }
        choices.retain(|_, g| !g.is_empty());
        Ok(choices)
    }
    fn merged_target(
        scene: &Scene,
        selected: &BTreeMap<String, Choice>,
        target: Target,
    ) -> Result<Rows> {
        if target == Target::Source {
            scene.merged_remote(selected)
        } else {
            scene.merged(selected, true)
        }
    }
    fn preview_target(&self, choices: &Choices, target: Target) -> Result<Value> {
        let mut result = json!({});
        let choices = self.effective(choices.clone(), true, target)?;
        for (id, selected) in &choices {
            let scene = self.scene(id)?;
            self.snapshot(scene)?;
            let rows = Self::merged_target(scene, selected, target)?;
            result[id] = Value::Array(
                rows.iter()
                    .map(|row| json!([key(row), row["translation"], row["line"]]))
                    .collect(),
            );
        }
        Ok(result)
    }
    fn preview(&mut self, choices: &Choices, target: Target) -> Result<Value> {
        self.sync_head()?;
        ensure!(
            self.opt.pr.is_some() || target == Target::Local,
            "未知提交目标"
        );
        if target == Target::Sync {
            let local = self.preview_target(choices, Target::Local)?;
            let source = self.preview_target(choices, Target::Source)?;
            let pr_head = self.opt.pr.as_ref().unwrap().info["headRefOid"]
                .as_str()
                .context("缺少 PR HEAD")?;
            return Ok(json!({
                "head": self.head,
                "prHead": pr_head,
                "scenes": local,
                "sourceScenes": source,
            }));
        }
        let result = self.preview_target(choices, target)?;
        let head = if target == Target::Source {
            self.opt.pr.as_ref().unwrap().info["headRefOid"]
                .as_str()
                .context("缺少 PR HEAD")?
        } else {
            &self.head
        };
        Ok(json!({"head": head, "scenes": result}))
    }
    fn apply(&mut self, choices: Choices, save: bool) -> Result<Value> {
        if save {
            self.sync_head()?;
            if self.opt.pr.is_some() {
                self.effective(choices.clone(), false, Target::Local)?;
            }
            self.check_groups(&choices, false, Target::Local)?;
            for (sid, group) in &choices {
                let scene = self.scene(sid)?;
                for (k, choice) in group {
                    let jp = scene.jp.get(k).map_or("", String::as_str);
                    if self.docs.contract.bindings.expected(k, jp).is_some() {
                        let row = scene.resolve(k, choice)?.context("缺少名签")?;
                        ensure!(
                            self.docs
                                .contract
                                .bindings
                                .violation(k, jp, translation(&row).unwrap_or(""))
                                .is_none(),
                            "{k} 名签不匹配"
                        );
                    }
                }
            }
        }
        let ids: BTreeSet<_> = choices
            .keys()
            .chain(self.store.applied.keys())
            .cloned()
            .collect();
        let mut updates = vec![];
        for id in ids {
            let scene = self.scene(&id)?;
            let (path, before) = self.snapshot(scene)?;
            let rows = scene.merged(choices.get(&id).unwrap_or(&BTreeMap::new()), false)?;
            let after = if rows == scene.work {
                scene.original.clone()
            } else if rows.is_empty() && scene.base.is_empty() {
                None
            } else {
                Some(storage::serialize(&rows))
            };
            updates.push(Update {
                id,
                path,
                before,
                after,
            });
        }
        let count: usize = choices.values().map(BTreeMap::len).sum();
        let previous = std::mem::replace(&mut self.store.applied, choices);
        let mut written = 0;
        let result = (|| -> Result<()> {
            for item in &updates {
                if item.after != item.before {
                    storage::write(&item.path, item.after.as_deref())?;
                }
                self.scenes.get_mut(&item.id).unwrap().digest = item.after.as_deref().map(hash);
                written += 1;
            }
            if save {
                self.store.save(&self.head, &self.scenes, None)?;
            }
            Ok(())
        })();
        if let Err(error) = result {
            self.store.applied = previous;
            for item in updates[..written].iter().rev() {
                if item.after != item.before {
                    storage::write(&item.path, item.before.as_deref())?;
                }
                self.scenes.get_mut(&item.id).unwrap().digest = item.before.as_deref().map(hash);
            }
            return Err(error);
        }
        Ok(json!({"applied":count,"scenes":updates.len(),"revision":self.store.revision}))
    }
    fn finish(&mut self, p: &Value, mut choices: Choices) -> Result<Value> {
        self.sync_head()?;
        ensure!(
            self.opt.pr.is_none() && self.head == self.base,
            "本地保留原稿仅适用于 HEAD 基准"
        );
        let sid = p["scene"].as_str().context("缺少场景")?;
        let scene = self.scene(sid)?;
        let selected = choices.remove(sid).context("缺少选择")?;
        ensure!(
            !selected.is_empty()
                && selected
                    .values()
                    .all(|c| matches!(c, Choice::Pick(Base::Old))),
            "请先全部选择现有稿"
        );
        for key in scene.pairs.keys() {
            let (a, b) = scene.pair(key)?;
            ensure!(
                a.and_then(translation) == b.and_then(translation) || selected.contains_key(key),
                "本场仍有待审条目"
            );
        }
        ensure!(
            scene.merged(&selected, true)? == scene.head,
            "选择与 HEAD 不同"
        );
        ensure!(
            git::bytes(
                &self.opt.root,
                &["diff", "--cached", "--name-only", "--", &scene.path]
            )?
            .is_empty(),
            "该场景有暂存改动"
        );
        let mut merged = self.store.applied.clone();
        merged.insert(sid.into(), selected);
        let mut result = self.apply(merged, true)?;
        result["choices"] = json!(self.store.applied);
        Ok(result)
    }
    #[cfg(test)]
    pub(super) fn check_replays(&self, choices: &Choices) -> Result<()> {
        self.check_groups(choices, true, self.opt.target)
    }
    fn check_groups(&self, choices: &Choices, committing: bool, target: Target) -> Result<()> {
        fn owner(k: &str) -> Option<&str> {
            match k.split(':').next()? {
                "choice" => Some("choices"),
                "literal" => Some("literals"),
                _ => k.split(':').nth(1),
            }
        }
        for (landing, origins) in &self.docs.catalog.landings {
            let sid = owner(landing).context("缺少跨条场号")?;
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
                    .with_context(|| format!("跨条译出缺少 {k}"))
            };
            let row = get(landing)?;
            for (k, _) in origins {
                ensure!(
                    row["line"].is_u64() && row["line"] == get(k)?["line"],
                    "{k} → {landing} 跨条行号不一致"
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
                let sid = owner(k).context("缺少场号")?;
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
                        scene.remote.as_ref().context("需要 PR 来源快照")?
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
                texts.insert(text.with_context(|| format!("{} 缺少关联正文 {k}", link.doc))?);
            }
            ensure!(
                texts.len() == 1,
                "{} · {} 需逐字一致：{}",
                link.doc,
                link.title,
                link.keys.join("、")
            );
        }
        Ok(())
    }
    fn prepare_commit(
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
                        "不能删除名签绑定 {key}"
                    );
                }
            }
            let rows = Self::merged_target(scene, selected, target)?;
            let head = if target == Target::Source {
                scene.remote.as_ref().context("需要 PR 来源快照")?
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
    fn commit(&mut self, p: &Value, choices: Choices) -> Result<Value> {
        self.sync_head()?;
        let target = Target::from_payload(p, self.opt.target)?;
        ensure!(target != Target::Feedback, "反馈模式不允许提交译稿");
        ensure!(
            self.opt.pr.is_some() || target == Target::Local,
            "未知提交目标"
        );
        if let Some(pr) = &self.opt.pr {
            if matches!(target, Target::Local | Target::Sync) {
                let branch = git::text(
                    &self.opt.root,
                    &["symbolic-ref", "--quiet", "--short", "HEAD"],
                )
                .context("提交到主分支前请切换出 detached HEAD")?;
                ensure!(
                    branch
                        == pr.info["baseRefName"]
                            .as_str()
                            .context("缺少 PR 基准分支")?,
                    "提交到主分支前请切换到 {}，当前为 {branch}",
                    pr.info["baseRefName"].as_str().unwrap()
                );
            }
        }
        let msg = p["message"].as_str().unwrap_or_default().trim();
        ensure!(
            !msg.is_empty() && msg.chars().count() <= 200 && !msg.contains('\0'),
            "提交说明需为 1–200 个字符"
        );
        let applied = choices.clone();
        let (local_choices, local_files) = if matches!(target, Target::Local | Target::Sync) {
            self.prepare_commit(&choices, Target::Local)?
        } else {
            (Choices::new(), BTreeMap::new())
        };
        let (source_choices, source_files) = if matches!(target, Target::Source | Target::Sync) {
            self.prepare_commit(&choices, Target::Source)?
        } else {
            (Choices::new(), BTreeMap::new())
        };
        ensure!(
            !local_files.is_empty() || !source_files.is_empty(),
            "所选条目与当前提交一致，没有可提交的改动"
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
                        "{path} 已有暂存内容，请先处理"
                    );
                }
            }
        }
        let pr_staged = if !source_files.is_empty() {
            let pr_parent = self.opt.pr.as_ref().context("需要 PR")?.info["headRefOid"]
                .as_str()
                .context("缺少 PR HEAD")?;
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
                .context("缺少 PR HEAD")?
                .to_owned();
            let id = staged.write(&self.opt.root, &pr_parent, msg)?;
            let refspec = format!("{id}:refs/heads/{}", pr.branch);
            git::text(&self.opt.root, &["push", "--", &pr.url, &refspec])
                .with_context(|| format!("推送失败，提交对象 {id}，请检查远端版本与权限"))?;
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
                    return Err(err.context(format!("PR 分支已推送 {pr_id}，但本地工作区写入失败")));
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
                        return Err(
                            err.context(format!("PR 分支已推送 {pr_id}，但本地主分支提交失败"))
                        );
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
        progress::begin("提交后重建");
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
        ensure!(p["reviewId"] == self.id, "审校会话已更新，请刷新页面");
        if let Some(old) = p.get("previous") {
            ensure!(
                *old == json!(self.store.applied),
                "回写记录已变化，请刷新页面"
            );
        }
        if matches!(route, "apply" | "commit" | "session" | "finish") && p.get("revision").is_some()
        {
            ensure!(
                p["revision"] == self.store.revision,
                "进度已在另一页面更新，请刷新页面"
            );
        }
        if let Some(pr) = &self.opt.pr {
            match route {
                "feedback" => {
                    ensure!(
                        self.opt.target == Target::Feedback,
                        "须使用 --target feedback"
                    );
                    return proposals::feedback(&self.opt.root, pr, &p);
                }
                "finish" => bail!("PR 模式请逐条审校"),
                "apply" | "commit" => {
                    ensure!(
                        self.opt.target != Target::Feedback,
                        "反馈模式不允许写入译稿"
                    );
                    if route == "apply" {
                        ensure!(
                            matches!(self.opt.target, Target::Local | Target::Sync),
                            "当前 PR 目标不允许回写工作区"
                        );
                    } else {
                        ensure!(
                            Target::from_payload(&p, self.opt.target)? != Target::Feedback,
                            "反馈模式不允许提交译稿"
                        );
                    }
                    proposals::current(&self.opt.root, pr)?;
                }
                _ => (),
            }
        }
        let choices =
            || serde_json::from_value::<Choices>(p["choices"].clone()).context("无效的审校选择");
        match route {
            "check" => self.check(&p),
            "check-related" => {
                let rows = p["rows"].as_array().context("缺少关联译文")?;
                ensure!(!rows.is_empty(), "未选择条目");
                let mut checked = BTreeMap::new();
                for row in rows {
                    let result = self.check(row)?;
                    let k = row["key"].as_str().context("缺少 key")?;
                    ensure!(checked.insert(k, result).is_none(), "重复条目 {k}");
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
            _ => bail!("接口不存在"),
        }
    }
}
