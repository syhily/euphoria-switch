use super::{
    model::*,
    storage::{self, optional, Store},
    *,
};
use std::{
    collections::BTreeSet,
    path::{Component, Path},
};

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
    let heads: BTreeMap<_, _> = scene.head.iter().map(|row| (key(row), translation(row))).collect();
    let sample = scene
        .work
        .iter()
        .find(|r| key(r) == meta.sample_key)
        .and_then(translation)
        .unwrap_or("")
        .chars()
        .take(52)
        .collect::<String>();
    let mut entries = vec![];
    let mut count = 0;
    let mut summary = json!({"introduced":0,"fixed":0,"both":0,"review":0,"reference":0});
    for row in scene
        .work
        .iter()
        .chain(scene.base.iter().filter(|row| scene.pairs[key(row)].1.is_none()))
    {
        let k = key(row);
        let (a, b) = scene.pair(k)?;
        let old = a.and_then(translation);
        let new = b.and_then(translation);
        let changed = old != new;
        if changed {
            count += 1;
        }
        let cards = docs.cards(scene, k, old, new, true);
        for card in &cards {
            let label = card["status"].as_str().unwrap();
            summary[label] = json!(summary[label].as_u64().unwrap_or(0) + 1);
        }
        let status = ["introduced", "both", "fixed", "review", "reference"]
            .into_iter()
            .find(|&s| cards.iter().any(|c| c["status"] == s));
        // The scene index counts JSONL records. Several records can share a script line.
        let global_line = first.zip(scene.pairs[k].1).map(|(start, index)| start + index);
        entries.push(json!({
            "key": k, "pc": row["pc"], "line": row["line"], "globalLine": global_line,
            "before": old, "after": new, "head": heads.get(k), "changed": changed,
            "diff": diff(old,new), "japanese": scene.jp.get(k).map_or("",String::as_str), "human":human.get(k),
            "constraints": cards, "constraintStatus": status
        }));
    }
    let blocks:Vec<Value>=entries.chunks(25).enumerate().map(|(i,chunk)|json!({"id":format!("block-{}",i+1),"number":i+1,"startIndex":25*i,"endIndex":25*i+chunk.len()-1,"startKey":chunk[0]["key"],"endKey":chunk.last().unwrap()["key"],"changedCount":chunk.iter().filter(|e|e["changed"]==true).count()})).collect();
    Ok(json!({
        "id":sid,"path":scene.path,"segment":meta.segment,"stage":docs.stage(num),"route":docs.route(num),
        "hLines":scene.h,"hReview":scene.h>0 || docs.has_guide(num,"key"),
        "emotional":docs.emotional(num) && scene.h==0 && !docs.has_guide(num,"key"),
        "speakers":&meta.speakers,"sample":sample,"sampleKey":meta.sample_key,"changeCount":count,"entries":entries,"constraintSummary":summary,
        "guides":docs.guides(num),"decisionGuides":docs.references(sid),"voiceGuides":docs.voices(&meta.speakers, sid),"blocks":blocks
    }))
}

impl Review {
    pub fn build(opt: Options, last: Option<&Value>) -> Result<Self> {
        let root = &opt.root;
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
        let mut paths = git::paths(&opt, &base)?;
        paths.extend(store.paths());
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
            for rev in [&head, &base] {
                if !snapshots.contains_key(rev) {
                    snapshots.insert(rev.clone(), git::snapshot(root, rev, &dirs)?);
                }
            }
        }
        let docs = documents::Index::load(root)?;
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
            .map(|&id| (format!("s{id}"), docs.stage(id)))
            .collect();
        let mut scenes = BTreeMap::new();
        let mut views = vec![];
        let mut total = 0;
        let full = opt.full || opt.paths == [SCENES];
        for path in &paths {
            let file = safe_path(root, path)?;
            let id = file
                .file_stem()
                .and_then(|s| s.to_str())
                .context("无效文件名")?
                .to_owned();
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
            let jp = reference("jp.jsonl", "japanese")?;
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
                id: id.clone(),
                path: path.clone(),
                original,
                digest,
                base: base_rows,
                work,
                head: rows(&head)?,
                jp,
                h: meta.h,
                pairs: BTreeMap::new(),
            };
            scene.index();
            let data = view(&scene, &docs, meta, first, &human)?;
            let changes = data["changeCount"].as_u64().unwrap();
            if changes == 0
                && !(full
                    && (matches!(id.as_str(), "choices" | "literals")
                        || id.starts_with('s') && id[1..].parse::<u32>().is_ok()))
            {
                continue;
            }
            total += changes;
            store.record(&scene)?;
            ensure!(scenes.insert(id.clone(), scene).is_none(), "场景 ID 重复 {id}");
            views.push(data);
        }
        if views.is_empty() && last.is_none() {
            bail!("指定路径没有可审校的场景，请尝试 --full");
        }
        let id = token()?;
        let corpus = if dirs.is_empty() {
            json!([])
        } else {
            corpus::load(root, &dirs, &head, &base, &snapshots, &docs)?
        };
        let slots = layout::slots(
            &opt.project,
            scenes.keys().filter_map(|id| id.strip_prefix('s')?.parse().ok()),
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
        for row in corpus.as_array().unwrap().iter().filter(|r| !r[2].is_null()) {
            for group in docs.catalog.groups(row[1].as_str().unwrap()) {
                related.entry(group).or_default().insert(row[0].as_str().unwrap());
            }
        }
        for scene in scenes.values() {
            for (key, jp) in &scene.jp {
                for group in docs.catalog.groups(jp) {
                    related.entry(group).or_default().insert(key);
                }
            }
        }
        public["sceneLinks"] = json!(docs.links);
        public["related"] = json!(related);
        public["corpus"] = corpus;
        public["scenes"] = Value::Array(views);
        if let Some(pr) = &opt.pr {
            public["pr"] = pr.info.clone();
        }
        if let Some(result) = last {
            public["lastCommit"] =
                json!({"hash":result["commit"],"message":result["message"],"url":result["commitUrl"]});
        }
        store.restore(&mut public)?;
        let page = render::html(&public)?;
        storage::write(&opt.output, Some(&page))?;
        println!(
            "已生成 {} 个场景、{total} 处变更: {}",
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
    fn check_head(&self) -> Result<()> {
        ensure!(git::head(&self.opt.root)? == self.head, "HEAD 已变动，请重新生成审校页");
        Ok(())
    }
    fn scene(&self, sid: &str) -> Result<&Scene> {
        self.scenes.get(sid).with_context(|| format!("未知场景 {sid}"))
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
    fn preview(&self, choices: &Choices) -> Result<Value> {
        self.check_head()?;
        let mut result = json!({});
        for (id, selected) in choices {
            let scene = self.scene(id)?;
            self.snapshot(scene)?;
            let rows = scene.merged(selected, true)?;
            result[id] = Value::Array(
                rows.iter()
                    .map(|row| json!([key(row), row["translation"], row["line"]]))
                    .collect(),
            );
        }
        Ok(json!({"head":self.head,"scenes":result}))
    }
    fn apply(&mut self, choices: Choices, save: bool) -> Result<Value> {
        let ids: BTreeSet<_> = choices.keys().chain(self.store.applied.keys()).cloned().collect();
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
        self.check_head()?;
        ensure!(
            self.opt.pr.is_none() && self.head == self.base,
            "本地保留原稿仅适用于 HEAD 基准"
        );
        let sid = p["scene"].as_str().context("缺少场景")?;
        let scene = self.scene(sid)?;
        let selected = choices.remove(sid).context("缺少选择")?;
        ensure!(
            !selected.is_empty() && selected.values().all(|c| matches!(c, Choice::Pick(Base::Old))),
            "请先全部选择现有稿"
        );
        for key in scene.pairs.keys() {
            let (a, b) = scene.pair(key)?;
            ensure!(
                a.and_then(translation) == b.and_then(translation) || selected.contains_key(key),
                "本场仍有待审条目"
            );
        }
        ensure!(scene.merged(&selected, true)? == scene.head, "选择与 HEAD 不同");
        ensure!(
            git::bytes(&self.opt.root, &["diff", "--cached", "--name-only", "--", &scene.path])?.is_empty(),
            "该场景有暂存改动"
        );
        let mut merged = self.store.applied.clone();
        merged.insert(sid.into(), selected);
        let mut result = self.apply(merged, true)?;
        result["choices"] = json!(self.store.applied);
        Ok(result)
    }
    pub(super) fn check_replays(&self, choices: &Choices) -> Result<()> {
        let mut cache = BTreeMap::new();
        for link in self.docs.links.iter().filter(|g| g.exact) {
            let selected = |k: &str| choices.get(k.split(':').nth(1)?).and_then(|c| c.get(k));
            if !link.keys.iter().any(|k| selected(k).is_some()) {
                continue;
            }
            let mut texts = BTreeSet::new();
            for k in &link.keys {
                let sid = k.split(':').nth(1).context("缺少场号")?;
                let text = if let Some(choice) = selected(k) {
                    self.scene(sid)?
                        .resolve(k, choice)?
                        .as_ref()
                        .and_then(translation)
                        .map(str::to_owned)
                } else if let Some(scene) = self.scenes.get(sid) {
                    scene
                        .head
                        .iter()
                        .find(|r| key(r) == k)
                        .and_then(translation)
                        .map(str::to_owned)
                } else {
                    if !cache.contains_key(sid) {
                        let path = format!("{SCENES}/{sid}.jsonl");
                        let bytes = git::bytes(&self.opt.root, &["show", &format!("{}:{path}", self.head)])?;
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
    fn commit(&mut self, p: &Value, choices: Choices) -> Result<Value> {
        self.check_head()?;
        let msg = p["message"].as_str().unwrap_or_default().trim();
        ensure!(
            !msg.is_empty() && msg.chars().count() <= 200 && !msg.contains('\0'),
            "提交说明需为 1–200 个字符"
        );
        let mut files = BTreeMap::new();
        for (sid, selected) in &choices {
            let scene = self.scene(sid)?;
            self.snapshot(scene)?;
            for (key, choice) in selected {
                if let Some(row) = scene.resolve(key, choice)? {
                    let text = translation(&row).unwrap_or("");
                    quality::validate(scene, key, text, &p["dispositions"])?;
                    self.docs
                        .catalog
                        .enforce(key, scene.jp.get(key).map_or("", String::as_str), text)?;
                }
            }
            let rows = scene.merged(selected, true)?;
            if rows != scene.head {
                files.insert(scene.path.clone(), storage::serialize(&rows));
            }
        }
        ensure!(!files.is_empty(), "所选条目与当前提交一致，没有可提交的改动");
        self.check_replays(&choices)?;
        if self.opt.pr.is_some() {
            for args in [
                vec!["diff", "--name-only", "HEAD", "--"],
                vec!["ls-files", "--others", "--exclude-standard"],
            ] {
                for path in git::text(&self.opt.root, &args)?.lines() {
                    ensure!(
                        self.scenes.values().any(|s| s.path == path),
                        "工作区包含审校范围外的改动: {path}"
                    );
                }
            }
        }
        let previous = self.store.applied.clone();
        self.apply(choices, false)?;
        let commit = match git::commit(&self.opt.root, &self.head, msg, &files) {
            Ok(id) => id,
            Err(err) => {
                if git::head(&self.opt.root)? == self.head {
                    self.apply(previous, false)?;
                }
                return Err(err);
            }
        };
        let mut result = json!({"commit":commit,"message":msg});
        if let Some(pr) = &mut self.opt.pr {
            let target = format!("HEAD:refs/heads/{}", pr.branch);
            git::text(&self.opt.root, &["push", &pr.url, &target])
                .with_context(|| format!("本地提交 {} 已创建，但推送失败", &commit[..12]))?;
            pr.info["headRefOid"] = json!(commit);
            result["commitUrl"] = json!(format!("{}/commit/{commit}", pr.url.trim_end_matches(".git")));
        }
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
        ensure!(p["reviewId"] == self.id, "审校会话已更新，请刷新页面");
        if let Some(old) = p.get("previous") {
            ensure!(*old == json!(self.store.applied), "回写记录已变化，请刷新页面");
        }
        if matches!(route, "apply" | "commit" | "session" | "finish") && p.get("revision").is_some() {
            ensure!(p["revision"] == self.store.revision, "进度已在另一页面更新，请重新生成");
        }
        let choices = || serde_json::from_value::<Choices>(p["choices"].clone()).context("无效的审校选择");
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
            "notebook" => self.store.save_book(&p),
            "session" => {
                self.store.save(&self.head, &self.scenes, Some(&p))?;
                Ok(json!({"revision":self.store.revision}))
            }
            "preview" => self.preview(&choices()?),
            "finish" => self.finish(&p, choices()?),
            "apply" => self.apply(choices()?, true),
            "commit" => self.commit(&p, choices()?),
            _ => bail!("接口不存在"),
        }
    }
}
