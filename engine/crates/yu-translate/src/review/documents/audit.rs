use super::*;

#[derive(Default)]
pub(super) struct Signals {
    triggers: BTreeMap<String, Vec<String>>,
    addresses: BTreeMap<(String, String), String>,
    pub(super) negative: Vec<(String, String)>,
}

fn rows<'a>(raw: &'a str, section: &str, header: &[&str]) -> Result<Vec<(usize, Vec<&'a str>)>> {
    let mut active = false;
    let mut found = false;
    let mut out = vec![];
    for (i, line) in raw.lines().map(str::trim).enumerate() {
        if let Some(t) = schema::section(line) {
            active = t == section;
            continue;
        }
        if line == "<!-- yu:end -->" {
            active = false;
            continue;
        }
        if let Some((_, t)) = heading(line) {
            active = t == section;
            continue;
        }
        if !active || !line.starts_with('|') || line.trim_matches(['|', '-', ':', ' ']).is_empty() {
            continue;
        }
        let n = i + 1;
        let cells: Vec<_> = line.trim_matches('|').split('|').map(str::trim).collect();
        ensure!(
            line.ends_with('|')
                && cells.len() == header.len()
                && cells.iter().all(|s| !s.is_empty()),
            "{section}:L{n} invalid column count or content"
        );
        if !found {
            ensure!(cells == header, "{section}:L{n} bad table header");
            found = true;
        } else {
            out.push((n, cells));
        }
    }
    Ok(out)
}
impl Index {
    pub(super) fn review_prompts(&mut self) -> Result<()> {
        let path = source_path("checks.md");
        let raw = &self.sources[&path];
        for (section, prefix, header, required) in [
            (
                "名签与选项",
                "binding",
                &["绑定 ID", "核对要求"][..],
                &["names", "choices"][..],
            ),
            (
                "审校提示",
                "pass",
                &["审次 ID", "标题", "审校要点"][..],
                &["compare", "cold", "read", "h"][..],
            ),
        ] {
            let mut missing: BTreeSet<_> = required.iter().copied().collect();
            for (line, c) in rows(raw, section, header)? {
                ensure!(
                    missing.remove(c[0]),
                    "checks.md:{line} unknown or duplicate ID {}",
                    c[0]
                );
                let id = format!("{prefix}:{}", c[0]);
                let title = if prefix == "pass" {
                    self.passes.push(id.clone());
                    c[1]
                } else {
                    section
                };
                self.docs.insert(
                    id.clone(),
                    json!({"id":id,"path":path,"line":line,"title":title,"excerpt":c.last()}),
                );
            }
            ensure!(
                missing.is_empty(),
                "checks.md missing {section} IDs: {missing:?}"
            );
        }
        Ok(())
    }
    pub(super) fn signals(&mut self, required: bool) -> Result<()> {
        let mut words = BTreeSet::new();
        let source = |file: &str| {
            self.sources
                .get(&source_path(file))
                .map_or("", String::as_str)
        };
        for (n, c) in rows(
            source("decisions.md"),
            "日文判例索引",
            &["判例 ID", "日文触发词", "对应小节"],
        )? {
            let id = format!("case:{}", c[0]);
            ensure!(
                c[0].bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                    && !self.docs.contains_key(&id),
                "decisions.md:L{n} invalid or duplicate decision ID {id}"
            );
            let mut targets = self.docs.iter().filter(|(k, d)| {
                k.starts_with("decisions.md:") && !k.contains(":L") && d["title"] == c[2]
            });
            let mut target = targets
                .next()
                .with_context(|| format!("decisions.md:L{n} section not found {}", c[2]))?
                .1
                .clone();
            ensure!(
                targets.next().is_none(),
                "decisions.md:L{n} duplicate section name"
            );
            target["id"] = json!(id);
            let triggers: Vec<_> = c[1].split('、').map(str::trim).map(str::to_owned).collect();
            ensure!(
                triggers
                    .iter()
                    .all(|s| !s.is_empty() && words.insert(s.clone())),
                "decisions.md:L{n} empty or duplicate trigger"
            );
            self.signals.triggers.insert(id.clone(), triggers);
            self.docs.insert(id, target);
        }
        for (n, c) in rows(
            source("voices.md"),
            "称呼对读",
            &["说话人", "日文称呼", "对象", "对读译法"],
        )? {
            let id = format!("voices.md:L{n}");
            let forms: Vec<_> = c[3].split('／').collect();
            ensure!(
                self.voices.has_profile(c[0])
                    && self.voices.has_profile(c[2])
                    && self.catalog.known(c[1])
                    && forms.len() > 1
                    && forms.iter().all(|s| !s.is_empty()),
                "{id} address, character, or parallel-reading translation is unregistered"
            );
            ensure!(
                self.signals
                    .addresses
                    .insert((c[0].into(), c[1].into()), id.clone())
                    .is_none(),
                "{id} duplicate address"
            );
            self.docs.insert(id.clone(),json!({"id":id,"line":n,"path":source_path("voices.md"),"title":format!("{}称呼{}",c[0],c[2]),"excerpt":c.join(" · "),"recipient":c[2],"forms":forms}));
        }
        ensure!(
            !required || (!self.signals.triggers.is_empty() && !self.signals.addresses.is_empty()),
            "missing Japanese decision index or address parallel table"
        );
        Ok(())
    }
    pub(crate) fn recommended<'a>(&'a self, jp: &'a str) -> impl Iterator<Item = &'a String> {
        self.signals
            .triggers
            .iter()
            .filter(move |(_, terms)| terms.iter().any(|w| jp.contains(w)))
            .map(|(doc, _)| doc)
    }
    pub(crate) fn addresses(
        &self,
        rows: &[Value],
        jp: &BTreeMap<String, String>,
    ) -> BTreeMap<String, Vec<Value>> {
        let mut recent = BTreeMap::<&str, (usize, &str)>::new();
        let mut result = BTreeMap::<String, Vec<Value>>::new();
        let mut last = None;
        let mut speaker = None;
        for (i, row) in rows.iter().enumerate() {
            let k = key(row);
            let sid = k.split(':').nth(1);
            let line = row["line"].as_u64();
            if last.map(|(s, _)| s) != Some(sid) {
                recent.clear();
            }
            let j = jp.get(k).map_or("", String::as_str);
            let labels = self.speaker_names(j);
            let new_line = line.is_none() || last != Some((sid, line));
            if new_line || !labels.is_empty() {
                speaker = if let [who] = labels.as_slice() {
                    Some(*who)
                } else {
                    None
                };
            }
            last = Some((sid, line));
            let Some(who) = speaker else { continue };
            let body = if labels.is_empty() {
                j
            } else {
                j.split_once(['「', '『', '（']).map_or(j, |p| p.1)
            };
            let mut seen = BTreeSet::new();
            for word in self.catalog.matches(body) {
                if !seen.insert(word) {
                    continue;
                }
                let Some(doc) = self.signals.addresses.get(&(who.into(), word.into())) else {
                    continue;
                };
                let turn = self.references(k).iter().any(|d| {
                    self.docs[d]["category"] == "转折" && self.docs[d]["character"] == who
                });
                if turn || self.catalog.scoped(word, k, j) {
                    recent.remove(doc.as_str());
                    continue;
                }
                let prev = recent
                    .insert(doc, (i, k))
                    .filter(|(p, _)| i - p <= 12)
                    .map(|(_, key)| key);
                result
                    .entry(k.into())
                    .or_default()
                    .push(json!({"doc":doc,"prev":prev,"source":word}));
            }
        }
        result
    }
    pub(crate) fn address_warnings(
        &self,
        rows: &[Value],
        jp: &BTreeMap<String, String>,
    ) -> BTreeMap<String, String> {
        let by_key: BTreeMap<_, _> = rows
            .iter()
            .map(|r| (key(r), r["translation"].as_str().unwrap_or("")))
            .collect();
        self.addresses(rows, jp)
            .into_iter()
            .flat_map(|(k, list)| list.into_iter().map(move |a| (k.clone(), a)))
            .filter_map(|(k, a)| {
                let prev = a["prev"].as_str()?;
                let doc = &self.docs[a["doc"].as_str()?];
                let form = |key: &str| {
                    let t = by_key[key];
                    let body = t.split_once('：').map_or(t, |p| p.1);
                    doc["forms"]
                        .as_array()?
                        .iter()
                        .filter_map(Value::as_str)
                        .filter(|v| body.contains(v))
                        .max_by_key(|s| s.len())
                };
                let (before, after) = (form(prev)?, form(&k)?);
                (before != after).then(|| {
                    (
                        k,
                        format!(
                            "{}：{prev} {before} → {after} · {}",
                            doc["title"].as_str().unwrap(),
                            a["doc"].as_str().unwrap()
                        ),
                    )
                })
            })
            .fold(BTreeMap::<String, String>::new(), |mut out, (k, w)| {
                out.entry(k)
                    .and_modify(|v| {
                        v.push_str("；");
                        v.push_str(&w);
                    })
                    .or_insert(w);
                out
            })
    }
    pub(crate) fn check_landings(&self, rows: &[Value]) -> Result<()> {
        let lines: BTreeMap<_, _> = rows.iter().map(|r| (key(r), r["line"].as_u64())).collect();
        for (k, origins) in &self.catalog.landings {
            for (src, _) in origins {
                ensure!(
                    lines.get(k.as_str()).is_some_and(Option::is_some)
                        && lines.get(k.as_str()) == lines.get(src.as_str()),
                    "cross-entry target is not on the same line: {src} → {k}"
                );
            }
        }
        Ok(())
    }
    pub(crate) fn audit(
        &self,
        rows: &[Value],
        jp: &BTreeMap<String, String>,
        extra: &[Value],
    ) -> Result<()> {
        self.audit_references(rows, jp, extra)?;
        let lines: BTreeMap<_, _> = rows.iter().map(|r| (key(r), r)).collect();
        for (k, origins) in &self.catalog.landings {
            for (src, _) in origins {
                self.catalog
                    .enforce(
                        k,
                        jp.get(k).map_or("", String::as_str),
                        lines[k.as_str()]["translation"]
                            .as_str()
                            .unwrap_or_default(),
                    )
                    .with_context(|| format!("{src} cross-entry translation target is invalid"))?;
            }
        }
        Ok(())
    }
    pub(crate) fn audit_references(
        &self,
        rows: &[Value],
        jp: &BTreeMap<String, String>,
        extra: &[Value],
    ) -> Result<()> {
        self.check_landings(rows)?;
        let lines: BTreeSet<_> = rows.iter().map(key).collect();
        for q in &self.quotations {
            for k in &q.endpoints {
                ensure!(
                    lines.contains(k.as_str()),
                    "{} positive example coordinate invalid {k}",
                    q.doc
                );
            }
        }
        for (id, triggers) in &self.signals.triggers {
            for word in triggers {
                ensure!(
                    jp.values().any(|j| j.contains(word)),
                    "{id} did not match Japanese trigger word {word}"
                );
            }
        }
        let sites: BTreeSet<_> = rows
            .iter()
            .chain(extra)
            .filter_map(|r| Some((r["script_id"].as_u64()?, r["pc"].as_u64()?)))
            .collect();
        let coords = Regex::new(r"s(\d+):pc(\d+)")?;
        for (path, s) in &self.sources {
            for (i, l) in s.lines().enumerate() {
                for cap in coords.captures_iter(l) {
                    let site = (cap[1].parse()?, cap[2].parse()?);
                    ensure!(
                        sites.contains(&site)
                            || lines.contains(format!("word:s{}:pc{}", site.0, site.1).as_str()),
                        "{path}:L{} invalid coordinate {}",
                        i + 1,
                        &cap[0]
                    );
                }
            }
        }
        println!(
            "mechanical contracts {}, Japanese decisions {}, address parallel {}, positive examples {}, counterexamples {}, cross-entry targets {}, option groups {}",
            self.contract.specs().count(),
            self.signals.triggers.len(),
            self.signals.addresses.len(),
            self.quotations.len(),
            self.signals.negative.len(),
            self.catalog.landings.len(),
            self.contract.bindings.choices.len()
        );
        Ok(())
    }
}
