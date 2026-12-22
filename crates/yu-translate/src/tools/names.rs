use std::collections::BTreeMap;
use std::collections::HashMap;
use std::fs;

use anyhow::Context;
use anyhow::Result;
use anyhow::ensure;
use regex::Regex;
use serde_json::Value;
use serde_json::json;

use crate::review::field;
use crate::review::key;
use crate::review::serialize;
use crate::tools::Project;
use crate::tools::changes;
use crate::tools::flag;
use crate::tools::get;
use crate::tools::option;
use crate::tools::read;
use crate::tools::val;
use crate::tools::validate;

pub fn run(p: &Project, mut args: Vec<String>) -> Result<i32> {
    let export = option(&mut args, "--export")?;
    let registrations = option(&mut args, "--registrations")?;
    ensure!(
        export.is_none() || registrations.is_none(),
        "provide only one name-tag source"
    );
    let apply = flag(&mut args, "--apply");
    let check = flag(&mut args, "--check");
    ensure!(
        args.is_empty() && !(apply && check),
        "usage: sync-names [--check | --apply]"
    );
    let meta: Value = serde_json::from_slice(&fs::read(p.input.join("metadata.json"))?)?;
    ensure!(meta["schema"] == crate::SCHEMA_V2, "name-tag sync requires v2 data");
    let profile = validate::profile(&meta, &mut args)?;
    let marks = profile["mark_map"].as_object().context("missing mark_map")?;
    let sites = profile["mark_sites"].as_object().context("missing mark_sites")?;
    let sources = profile["source_marks"].as_array().context("missing source_marks")?;
    let targets = profile["marks"].as_array().context("missing marks")?;
    ensure!(!sources.is_empty() && !sites.is_empty(), "recognition marks are empty");
    let mut expected = BTreeMap::new();
    for source in sources {
        let mark = source.as_str().context("invalid mark")?;
        ensure!(
            sites.values().any(|s| s == source) && marks.get(mark).is_some_and(|m| targets.contains(m)),
            "missing mark registration or mapping {mark}"
        );
    }
    for (k, source) in sites {
        let mark = source.as_str().context("invalid mark_sites")?;
        ensure!(sources.contains(source), "unregistered recognition mark {mark}");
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
                .context("export file is missing characters")?
            {
                let pc = row["pc"].as_u64().context("registration is missing pc")?;
                ensure!(
                    table
                        .insert(pc, (val(row, "match").to_owned(), val(row, "name").to_owned()))
                        .is_none(),
                    "duplicate pc{pc}"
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
                        args.next().context("missing match name")??,
                        args.next().context("missing display name")??,
                    );
                    ensure!(table.insert(pc, pair).is_none(), "duplicate pc{pc}");
                }
            }
        }
        ensure!(!table.is_empty(), "external name-tag table is empty");
        for row in &original {
            let pc = row["pc"].as_u64().context("missing pc")?;
            let (matched, display) = table
                .remove(&pc)
                .with_context(|| format!("external name tags are missing pc{pc}"))?;
            ensure!(
                matched == val(row, "match") && display == val(row, "name"),
                "external name tags for pc{pc} differ"
            );
        }
        ensure!(table.is_empty(), "external name tags contain extra registrations");
    }
    let by_key: HashMap<_, _> = original.iter().map(|r| (key(r), r)).collect();
    ensure!(
        !names.is_empty() && names.len() == original.len(),
        "character registry is incomplete"
    );
    let path = p.group("literals", "");
    let mut literals = read(&path)?;
    let jp_literals = field(read(&p.group("literals", ".jp"))?, "text");
    let old: HashMap<_, _> = literals.iter().map(|row| (key(row), val(row, "translation"))).collect();
    let mut prefixes = HashMap::new();
    let sep = val(&profile, "two_part_separator");
    for row in &names {
        let k = key(row);
        let jp = by_key
            .get(k)
            .with_context(|| format!("{k} missing Japanese registration"))?;
        let sid = row["script_id"].as_u64().context("missing script_id")?;
        let pc = row["pc"].as_u64().context("missing pc")?;
        ensure!(
            ["script_id", "pc", "match", "name"]
                .iter()
                .all(|&col| row[col] == jp[col]),
            "{k} Japanese registration differs"
        );
        let src = val(row, "match");
        let target = val(row, "match_translation");
        let name = val(row, "name_translation");
        ensure!(
            !src.is_empty() && !target.trim().is_empty() && !name.trim().is_empty(),
            "{k} name tag is empty"
        );
        if !sep.is_empty() && src.contains(sep) {
            let (left, right) = target
                .rsplit_once(sep)
                .with_context(|| format!("{k} missing two-part name tag"))?;
            ensure!(
                !left.trim().is_empty()
                    && !right.trim().is_empty()
                    && (src.rsplit_once(sep).map_or(src, |(l, _)| l) != val(row, "name") || left == name),
                "{k} two-part name tag does not match name plate"
            );
        }
        for (window, source, cn) in [(1, src, target), (2, val(row, "name"), name)] {
            let site = format!("literal:s{sid}:pc{pc}:w{window}:s0");
            if jp_literals.contains_key(&site) || old.contains_key(site.as_str()) {
                ensure!(
                    expected.insert(site.clone(), (source, cn)).is_none(),
                    "duplicate registration {site}"
                );
            }
            if window == 1 {
                for m in sources {
                    let Some(mark) = m.as_str() else {
                        continue;
                    };
                    let out = val(&profile["mark_map"], mark);
                    let prior = old.get(site.as_str()).copied().unwrap_or(target);
                    ensure!(
                        !prior.trim().is_empty() && !out.is_empty(),
                        "{site} old name tag or mark is empty"
                    );
                    ensure!(
                        prefixes
                            .insert(format!("{src}{mark}"), (format!("{prior}{out}"), format!("{cn}{out}")))
                            .is_none(),
                        "{k} duplicate name tag"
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
            ensure!(get(&jp_literals, k) == src, "{k} registered source text does not match");
            if row["translation"] != cn {
                row["translation"] = json!(cn);
                changed += 1;
            }
        }
    }
    ensure!(expected.is_empty(), "missing registration point {:?}", expected.keys());
    if changed > 0 {
        pending.push((path, serialize(&literals)));
    }
    let mut checked = 0;
    let ids = p.ids()?;
    ensure!(!ids.is_empty(), "scene files not found");
    for sid in ids {
        let jp = field(read(&p.scene(sid, ".jp"))?, "japanese");
        let file = p.scene(sid, "");
        let mut rows = read(&file)?;
        ensure!(
            rows.len() == jp.len(),
            "s{sid} manuscript and source entry counts differ"
        );
        let mut dirty = false;
        for row in &mut rows {
            let k = key(row);
            let source = jp.get(k).with_context(|| format!("{k} missing Japanese"))?;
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
                let body = cn.strip_prefix(prior).with_context(|| {
                    format!("{k} translation prefix does not match registration; verify manually first")
                })?;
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
        "Checked {} characters, {registrations} registrations, {checked} dialogue prefixes, {changed} differences",
        names.len()
    );
    if apply {
        changes(pending)?;
    }
    Ok(i32::from(!apply && changed > 0))
}
