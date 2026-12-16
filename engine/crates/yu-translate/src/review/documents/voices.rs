use super::*;

#[derive(Default)]
pub(super) struct Voices {
    profiles: BTreeMap<String, String>,
    aliases: BTreeMap<String, String>,
    by_scene: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    anchors: BTreeMap<String, String>,
}

impl Voices {
    pub(super) fn for_speaker<'a>(
        &'a self,
        sid: &str,
        name: &str,
    ) -> impl Iterator<Item = &'a String> {
        self.profiles.get(name).into_iter().chain(
            self.by_scene
                .get(sid)
                .and_then(|m| m.get(name))
                .into_iter()
                .flatten(),
        )
    }
    pub(super) fn has_profile(&self, name: &str) -> bool {
        self.profiles.contains_key(name)
    }
}
impl Index {
    pub(super) fn parse_voices(&mut self, file: &str, raw: &str) -> Result<()> {
        let profiles = file == "voices.md";
        let mut section = "";
        let mut header = false;
        for (i, line) in raw.lines().map(str::trim).enumerate() {
            if let Some(name) = schema::section(line).or_else(|| line.strip_prefix("## ")) {
                section = name.trim();
                header = false;
                continue;
            }
            if !line.starts_with('|')
                || (profiles && section != "主要角色")
                || line.trim_matches(['|', '-', ':', ' ']).is_empty()
            {
                continue;
            }
            let n = i + 1;
            let id = format!("{file}:L{n}");
            ensure!(line.ends_with('|'), "{id} table row missing terminator");
            let cells: Vec<_> = line.trim_matches('|').split('|').map(str::trim).collect();
            if !header {
                ensure!(
                    if profiles {
                        cells == ["角色", "身份", "常用口吻", "情绪与阶段变化", "关联名签"]
                    } else {
                        cells == ["场景", "类型", "审校要点"]
                    },
                    "{id} invalid voice table header"
                );
                header = true;
                continue;
            }
            ensure!(
                cells.iter().all(|s| !s.is_empty()),
                "{id} voice table contains an empty field"
            );
            let path = source_path(file);
            if profiles {
                let [name, role, habit, arc, labels] = cells.as_slice() else {
                    bail!("{id} character table needs five columns")
                };
                ensure!(
                    self.voices
                        .profiles
                        .insert(name.to_string(), id.clone())
                        .is_none(),
                    "{id} duplicate character {name}"
                );
                for alias in std::iter::once(*name)
                    .chain(labels.split('、').map(str::trim).filter(|s| *s != "—"))
                {
                    ensure!(
                        !alias.is_empty()
                            && self
                                .voices
                                .aliases
                                .insert(alias.into(), name.to_string())
                                .is_none(),
                        "{id} name-tag conflict {alias}"
                    );
                }
                self.docs.insert(
                    id.clone(),
                    json!({"id":id,"path":path,"line":n,"title":name,"role":role,"excerpt":habit,"arc":arc}),
                );
            } else {
                let [sid, kind @ ("转折" | "细读"), note] = cells.as_slice() else {
                    bail!("{id} per-scene voice needs scene, turn or close-reading, and review points")
                };
                ensure!(
                    self.voices.profiles.contains_key(section),
                    "{id} unregistered character {section}"
                );
                ensure!(
                    sid.strip_prefix('s')
                        .is_some_and(|v| v.parse::<u32>().is_ok()),
                    "{id} invalid scene number {sid}"
                );
                let keys = self.voice_refs(sid, note, &id)?;
                self.voices
                    .by_scene
                    .entry(sid.to_string())
                    .or_default()
                    .entry(section.into())
                    .or_default()
                    .push(id.clone());
                self.docs.insert(id.clone(),json!({"id":id,"path":path,"line":n,"title":format!("{section} · {kind}"),"character":section,"scope":sid,"kind":"voice","category":kind,"excerpt":note,"keys":keys}));
            }
        }
        Ok(())
    }

    fn voice_refs(&mut self, owner: &str, note: &str, id: &str) -> Result<Vec<String>> {
        static PCS: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?:(s[0-9]+):)?pc([0-9]+(?:[–~-](?:pc)?[0-9]+)?(?:、(?:pc)?[0-9]+(?:[–~-](?:pc)?[0-9]+)?)*)")
                .unwrap()
        });
        let mut anchors = vec![];
        let mut local = BTreeSet::new();
        for c in PCS.captures_iter(note) {
            let sid = c.get(1).map_or(owner, |s| s.as_str());
            for range in c[2].replace("pc", "").split('、') {
                let pcs = numbers(range);
                ensure!(!pcs.is_empty(), "{id} invalid coordinate range {range}");
                for (i, pc) in pcs.iter().enumerate() {
                    let key = format!("word:{sid}:pc{pc}");
                    if i == 0 || i + 1 == pcs.len() {
                        self.voices.anchors.insert(key.clone(), id.to_owned());
                        if !anchors.contains(&key) {
                            anchors.push(key.clone());
                        }
                    }
                    if sid == owner {
                        local.insert(key);
                    }
                }
            }
        }
        for k in local {
            self.refs.entry(k).or_default().push(id.to_owned());
        }
        Ok(anchors)
    }

    pub(in crate::review) fn check_voices(&self, keys: &BTreeSet<&str>) -> Result<()> {
        for sid in self.voices.by_scene.keys() {
            ensure!(
                self.scenes.contains_key(&sid[1..].parse()?),
                "per-scene voice references unknown scene {sid}"
            );
        }
        for (k, id) in &self.voices.anchors {
            ensure!(
                keys.contains(k.as_str()),
                "{id} voice coordinate does not exist: {k}"
            );
        }
        Ok(())
    }

    pub(in crate::review) fn speaker_names<'a>(&'a self, text: &str) -> Vec<&'a str> {
        let Some((label, _)) = text.split_once(['「', '『', '（', '：']) else {
            return vec![];
        };
        let name = label.rsplit('／').next().unwrap_or_default();
        name.split(['、', '＆', '和', 'と'])
            .filter_map(|s| self.voices.aliases.get(s).map(String::as_str))
            .collect()
    }

    pub fn voices(&self, speakers: &str, sid: &str, spoken: &BTreeSet<&str>) -> Vec<Value> {
        let notes = self.voices.by_scene.get(sid);
        let mut names = vec![];
        for label in speakers
            .split(['、', ',', '，'])
            .chain(spoken.iter().copied())
            .chain(notes.into_iter().flat_map(|m| m.keys().map(String::as_str)))
        {
            let raw = label.rsplit('／').next().unwrap().trim();
            let name = self.voices.aliases.get(raw).map_or(raw, String::as_str);
            if (self.voices.profiles.contains_key(name) || self.examples.contains_key(name))
                && !names.contains(&name)
            {
                names.push(name);
            }
        }
        names.sort_by_key(|name| !notes.is_some_and(|m| m.contains_key(*name)));
        let prefix = format!("word:{sid}:");
        names
            .into_iter()
            .map(|name| {
                let doc = self.voices.profiles.get(name);
                let summary = doc.map_or("Compare against the character examples.", |id| {
                    self.docs[id]["excerpt"].as_str().unwrap()
                });
                let cases = notes.and_then(|m| m.get(name)).map_or(&[][..], Vec::as_slice);
                let mut examples: Vec<_> = self.examples.get(name).into_iter().flatten().collect();
                examples.sort_by_key(|e| {
                    !e["keys"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|k| k.as_str().unwrap().starts_with(&prefix))
                });
                examples.truncate(3);
                json!({"character":name,"summary":summary,"doc":doc,"cases":cases,"examples":examples})
            })
            .collect()
    }
}
