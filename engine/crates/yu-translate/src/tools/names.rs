use super::*;

pub(super) fn run(p: &Project, mut args: Vec<String>) -> Result<i32> {
    let export = option(&mut args, "--export")?;
    let registrations = option(&mut args, "--registrations")?;
    ensure!(
        export.is_none() || registrations.is_none(),
        "只需一种名签来源"
    );
    let apply = flag(&mut args, "--apply");
    let check = flag(&mut args, "--check");
    ensure!(
        args.is_empty() && !(apply && check),
        "用法：sync-names [--check | --apply]"
    );
    let meta: Value = serde_json::from_slice(&fs::read(p.input.join("metadata.json"))?)?;
    ensure!(meta["schema"] == crate::SCHEMA_V2, "名签同步需要 v2 数据");
    let profile = validate::profile(&meta, &mut args)?;
    let marks = profile["mark_map"].as_object().context("缺少 mark_map")?;
    let sites = profile["mark_sites"]
        .as_object()
        .context("缺少 mark_sites")?;
    let sources = profile["source_marks"]
        .as_array()
        .context("缺少 source_marks")?;
    let targets = profile["marks"].as_array().context("缺少 marks")?;
    ensure!(!sources.is_empty() && !sites.is_empty(), "识别记号为空");
    let mut expected = BTreeMap::new();
    for source in sources {
        let mark = source.as_str().context("无效记号")?;
        ensure!(
            sites.values().any(|s| s == source)
                && marks.get(mark).is_some_and(|m| targets.contains(m)),
            "缺少记号注册或映射 {mark}"
        );
    }
    for (k, source) in sites {
        let mark = source.as_str().context("无效 mark_sites")?;
        ensure!(sources.contains(source), "未登记的识别记号 {mark}");
        expected.insert(k.clone(), (mark, val(&profile["mark_map"], mark)));
    }
    let names = read(&p.group("characters", ""))?;
    let original = read(&p.group("characters", ".jp"))?;
    if let Some(path) = export.as_ref().or(registrations.as_ref()) {
        let data = fs::read_to_string(path)?;
        let mut table = BTreeMap::new();
        if export.is_some() || path.ends_with(".json") {
            let data: Value = serde_json::from_str(&data)?;
            for row in data["characters"]
                .as_array()
                .context("导出文件缺少 characters")?
            {
                let pc = row["pc"].as_u64().context("注册缺少 pc")?;
                ensure!(
                    table
                        .insert(
                            pc,
                            (val(row, "match").to_owned(), val(row, "name").to_owned())
                        )
                        .is_none(),
                    "重复 pc{pc}"
                );
            }
        } else {
            let pattern = Regex::new(r#"^pc=\s*(\d+) GOSUB \["es\.CHAR\.NAME", (.*)\]$"#)?;
            let quoted = Regex::new(r#""(?:[^"\\]|\\.)*""#)?;
            for line in data.lines() {
                if let Some(c) = pattern.captures(line.trim()) {
                    let pc = c[1].parse::<u64>()?;
                    let mut args = quoted
                        .find_iter(&c[2])
                        .map(|m| serde_json::from_str::<String>(m.as_str()));
                    let pair = (
                        args.next().context("缺少匹配名")??,
                        args.next().context("缺少显示名")??,
                    );
                    ensure!(table.insert(pc, pair).is_none(), "重复 pc{pc}");
                }
            }
        }
        ensure!(!table.is_empty(), "外部名签表为空");
        for row in &original {
            let pc = row["pc"].as_u64().context("缺少 pc")?;
            let (matched, display) = table
                .remove(&pc)
                .with_context(|| format!("外部名签缺少 pc{pc}"))?;
            ensure!(
                matched == val(row, "match") && display == val(row, "name"),
                "pc{pc} 外部名签不一致"
            );
        }
        ensure!(table.is_empty(), "外部名签包含额外注册点");
    }
    let by_key: HashMap<_, _> = original.iter().map(|r| (key(r), r)).collect();
    ensure!(
        !names.is_empty() && names.len() == original.len(),
        "角色注册表不完整"
    );
    let path = p.group("literals", "");
    let mut literals = read(&path)?;
    let jp_literals = field(read(&p.group("literals", ".jp"))?, "text");
    let old: HashMap<_, _> = literals
        .iter()
        .map(|row| (key(row), val(row, "translation")))
        .collect();
    let mut prefixes = HashMap::new();
    let sep = val(&profile, "two_part_separator");
    for row in &names {
        let k = key(row);
        let jp = by_key.get(k).with_context(|| format!("{k} 缺少日文注册"))?;
        let sid = row["script_id"].as_u64().context("缺少 script_id")?;
        let pc = row["pc"].as_u64().context("缺少 pc")?;
        ensure!(
            ["script_id", "pc", "match", "name"]
                .iter()
                .all(|&col| row[col] == jp[col]),
            "{k} 日文注册不一致"
        );
        let src = val(row, "match");
        let target = val(row, "match_translation");
        let name = val(row, "name_translation");
        ensure!(
            !src.is_empty() && !target.trim().is_empty() && !name.trim().is_empty(),
            "{k} 名签为空"
        );
        if !sep.is_empty() && src.contains(sep) {
            let (left, right) = target
                .rsplit_once(sep)
                .with_context(|| format!("{k} 缺少两段名签"))?;
            ensure!(
                !left.trim().is_empty()
                    && !right.trim().is_empty()
                    && (src.rsplit_once(sep).unwrap().0 != val(row, "name") || left == name),
                "{k} 两段名签与名牌不一致"
            );
        }
        for (window, source, cn) in [(1, src, target), (2, val(row, "name"), name)] {
            let site = format!("literal:s{sid}:pc{pc}:w{window}:s0");
            if jp_literals.contains_key(&site) || old.contains_key(site.as_str()) {
                ensure!(
                    expected.insert(site.clone(), (source, cn)).is_none(),
                    "重复注册 {site}"
                );
            }
            if window == 1 {
                for m in sources {
                    let mark = m.as_str().unwrap();
                    let out = val(&profile["mark_map"], mark);
                    let prior = old.get(site.as_str()).copied().unwrap_or(target);
                    ensure!(
                        !prior.trim().is_empty() && !out.is_empty(),
                        "{site} 旧名签或记号为空"
                    );
                    ensure!(
                        prefixes
                            .insert(
                                format!("{src}{mark}"),
                                (format!("{prior}{out}"), format!("{cn}{out}"))
                            )
                            .is_none(),
                        "{k} 名签重复"
                    );
                }
            }
        }
    }
    let mut pending = vec![];
    let mut changed = 0;
    let registrations = expected.len();
    for row in &mut literals {
        let k = key(row);
        if let Some((src, cn)) = expected.remove(k) {
            ensure!(get(&jp_literals, k) == src, "{k} 注册原文不匹配");
            if row["translation"] != cn {
                row["translation"] = json!(cn);
                changed += 1;
            }
        }
    }
    ensure!(expected.is_empty(), "缺少注册点 {:?}", expected.keys());
    if changed > 0 {
        pending.push((path, serialize(&literals)));
    }
    let mut checked = 0;
    let ids = p.ids()?;
    ensure!(!ids.is_empty(), "未找到场景文件");
    for sid in ids {
        let jp = field(read(&p.scene(sid, ".jp"))?, "japanese");
        let file = p.scene(sid, "");
        let mut rows = read(&file)?;
        ensure!(rows.len() == jp.len(), "s{sid} 主稿与原文条数不同");
        let mut dirty = false;
        for row in &mut rows {
            let k = key(row);
            let source = jp.get(k).with_context(|| format!("{k} 缺少日文"))?;
            if row["source"] != "word" {
                continue;
            }
            let Some((prior, target)) = source
                .char_indices()
                .map(|(i, c)| i + c.len_utf8())
                .find_map(|i| prefixes.get(&source[..i]))
            else {
                continue;
            };
            checked += 1;
            let cn = val(row, "translation");
            if !cn.starts_with(target) {
                let body = cn
                    .strip_prefix(prior)
                    .with_context(|| format!("{k} 译文前缀与注册不符，请先人工核对"))?;
                row["translation"] = json!(format!("{target}{body}"));
                dirty = true;
                changed += 1;
            }
        }
        if dirty {
            pending.push((file, serialize(&rows)));
        }
    }
    println!(
        "核对 {} 个角色、{registrations} 个注册点、{checked} 个台词前缀，差异 {changed} 条",
        names.len()
    );
    if apply {
        changes(pending)?;
    }
    Ok(i32::from(!apply && changed > 0))
}
