use super::*;

#[derive(Default)]
pub(in crate::review) struct SceneInfo {
    pub segment: String,
    pub h: usize,
    pub speakers: String,
    pub sample_key: String,
}

#[derive(serde::Serialize)]
pub(crate) struct SceneLink {
    pub title: String,
    pub keys: Vec<String>,
    pub exact: bool,
    pub doc: String,
    pub note: String,
}

fn word_scene(key: &str) -> Option<u32> {
    let (sid, pc) = key.strip_prefix("word:s")?.split_once(":pc")?;
    pc.parse::<u32>().ok()?;
    sid.parse().ok()
}

impl Index {
    pub(in crate::review) fn link_choices(&mut self) {
        let binding = self
            .docs
            .get("binding:choices")
            .cloned()
            .unwrap_or_default();
        for keys in &self.contract.bindings.choices {
            let doc = format!("choice:{}", keys[0]);
            let title = format!("选项 {}", keys[0]);
            self.docs.insert(doc.clone(),json!({"id":doc,"kind":"link","title":format!("逐字 · {title}"),"path":binding["path"],"line":binding["line"],"excerpt":binding["excerpt"],"keys":keys}));
            for k in keys {
                self.refs.entry(k.clone()).or_default().push(doc.clone());
            }
            self.links.push(SceneLink {
                title,
                keys: keys.clone(),
                exact: true,
                doc,
                note: binding["excerpt"].as_str().unwrap_or_default().into(),
            });
        }
    }
    pub(super) fn parse_scenes(&mut self, raw: &str) -> Result<()> {
        let mut section = "";
        let mut table = String::new();
        for (i, line) in raw.lines().map(str::trim).enumerate() {
            if let Some(title) = schema::section(line) {
                section = title;
            }
            if let Some((_, title)) = heading(line) {
                section = title;
            }
            if !line.starts_with('|') {
                table.clear();
                continue;
            }
            let n = i + 1;
            ensure!(
                line.ends_with('|') && line.len() > 1,
                "scenes.md:{n} 表格行缺少结束符"
            );
            let cells: Vec<_> = line[1..line.len() - 1]
                .split('|')
                .map(|s| s.trim().trim_matches('`'))
                .collect();
            if line.trim_matches(['|', '-', ':', ' ']).is_empty() {
                continue;
            }
            if table.is_empty() {
                table = cells.join("|");
                ensure!(
                    matches!(
                        table.as_str(),
                        "在 Review 里|看什么"
                            | "分段|场号|定位"
                            | "场景|H 行|主要说话人|样例 key"
                            | "核对方式|事件|对应 key|取舍依据"
                            | "路线|场号范围"
                            | "阶段|场号范围|剧情|对读重点"
                            | "场景|类型|事件|审校要点"
                    ),
                    "scenes.md:{n} 无法识别的表头 {table}"
                );
                continue;
            }
            ensure!(
                cells.iter().all(|c| !c.is_empty()),
                "scenes.md:{n} 空单元格请填 —"
            );
            match (table.as_str(), cells.as_slice()) {
                ("在 Review 里|看什么", [_, _]) | ("分段|场号|定位", [_, _, _]) => (),
                ("路线|场号范围", [route, scope]) => {
                    let ids = numbers(scope);
                    ensure!(!ids.is_empty(), "scenes.md:{n} 无效路线范围");
                    for id in ids {
                        ensure!(
                            self.routes.insert(id, route.to_string()).is_none(),
                            "scenes.md:{n} 重复路线 s{id}"
                        );
                    }
                }
                ("阶段|场号范围|剧情|对读重点", [_, scope, _, _])
                | ("场景|类型|事件|审校要点", [scope, "H" | "情感", _, _]) => {
                    ensure!(!numbers(scope).is_empty(), "scenes.md:{n} 无效场景范围");
                    self.guide_row("scenes.md", section, n, line);
                }
                ("场景|H 行|主要说话人|样例 key", [scene, h, speakers, key]) => {
                    ensure!(
                        section
                            .strip_prefix("seg")
                            .is_some_and(|s| s.parse::<u32>().is_ok()),
                        "scenes.md:{n} 缺少分段标题"
                    );
                    let sid = scene
                        .strip_prefix('s')
                        .and_then(|id| id.parse::<u32>().ok())
                        .with_context(|| format!("scenes.md:{n} 无效场号 {scene}"))?;
                    ensure!(
                        word_scene(key) == Some(sid),
                        "scenes.md:{n} {scene} 的样例坐标无效: {key}"
                    );
                    let info = SceneInfo {
                        segment: section.into(),
                        h: h.parse()
                            .with_context(|| format!("scenes.md:{n} 无效 H 行数"))?,
                        speakers: if *speakers == "—" {
                            String::new()
                        } else {
                            speakers.to_string()
                        },
                        sample_key: key.to_string(),
                    };
                    ensure!(
                        self.scenes.insert(sid, info).is_none(),
                        "scenes.md:{n} 重复场号 {scene}"
                    );
                }
                (
                    "核对方式|事件|对应 key|取舍依据",
                    [mode @ ("逐字" | "对读"), title, coords, note],
                ) => {
                    let keys: Vec<_> = coords
                        .split('、')
                        .map(|s| s.trim().trim_matches('`').to_owned())
                        .collect();
                    ensure!(
                        keys.len() >= 2 && keys.iter().collect::<BTreeSet<_>>().len() == keys.len(),
                        "scenes.md:{n} 关联需要至少两个不同坐标"
                    );
                    ensure!(
                        !self.links.iter().any(|g| g.title == *title),
                        "scenes.md:{n} 重复关联 {title}"
                    );
                    let doc = format!("scenes.md:L{n}");
                    for key in &keys {
                        ensure!(
                            word_scene(key).is_some(),
                            "scenes.md:{n} 无效关联坐标 {key}"
                        );
                        self.refs.entry(key.clone()).or_default().push(doc.clone());
                    }
                    self.docs.insert(doc.clone(),json!({"id":doc,"title":format!("{mode} · {title}"),"path":source_path("scenes.md"),"line":n,"kind":"link","excerpt":note}));
                    self.links.push(SceneLink {
                        title: title.to_string(),
                        keys,
                        exact: *mode == "逐字",
                        doc,
                        note: note.to_string(),
                    });
                }
                _ => bail!("scenes.md:{n} 行与表头不符：{table}"),
            }
        }
        Ok(())
    }
    pub(crate) fn check_samples(&self, rows: &[Value]) -> Result<()> {
        let keys: BTreeSet<_> = rows.iter().map(key).collect();
        for k in &keys {
            if let Some(id) = word_scene(k) {
                ensure!(self.scenes.contains_key(&id), "scenes.md 缺少场景 s{id}");
            }
        }
        for (&id, info) in &self.scenes {
            ensure!(
                keys.contains(info.sample_key.as_str()),
                "scenes.md 样例 key 在主稿中不存在：{}",
                info.sample_key
            );
            ensure!(
                self.routes.contains_key(&id) && self.has_guide(id, "stage"),
                "scenes.md s{id} 缺少路线或阶段"
            );
        }
        self.check_voices(&keys)?;
        self.check_landings(rows)?;
        for link in &self.links {
            for k in &link.keys {
                ensure!(
                    keys.contains(k.as_str()),
                    "{} 关联 key 在主稿中不存在：{k}",
                    link.doc
                );
            }
        }
        Ok(())
    }

    pub(crate) fn scene_summary(&self) -> String {
        let exact = self.links.iter().filter(|g| g.exact).count();
        format!(
            "场景样例 {}，逐字回放 {exact} 组，对读 {} 组，声线判例 {} 条",
            self.scenes.len(),
            self.links.len() - exact,
            self.docs
                .values()
                .filter(|doc| doc["kind"] == "voice")
                .count()
        )
    }

    pub(crate) fn mismatches(&self, rows: &[Value]) -> Vec<&SceneLink> {
        let by_key: BTreeMap<_, _> = rows
            .iter()
            .map(|r| (key(r), r["translation"].as_str()))
            .collect();
        self.links
            .iter()
            .filter(|g| {
                g.exact
                    && g.keys
                        .iter()
                        .any(|k| by_key.get(k.as_str()) != by_key.get(g.keys[0].as_str()))
            })
            .collect()
    }
}
