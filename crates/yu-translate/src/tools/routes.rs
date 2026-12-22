use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::PathBuf;

use anyhow::Result;
use anyhow::bail;
use anyhow::ensure;
use regex::Regex;

use crate::review::documents::routes::RouteLine;
use crate::tools::Project;
use crate::tools::flag;
use crate::tools::option;
use crate::tools::val;

pub fn run(p: &Project, mut args: Vec<String>) -> Result<i32> {
    let want_name = option(&mut args, "--name")?;
    let check_notes = flag(&mut args, "--check-notes");
    let fix_quotes = flag(&mut args, "--fix-note-quotes");
    ensure!(
        args.is_empty() && !(check_notes && fix_quotes),
        "routes [--name NAME] [--check-notes | --fix-note-quotes]"
    );
    let docs = p.documents()?;
    let all = p.all()?;
    docs.check_samples(&all.text)?;
    if docs.routes_order.is_empty() {
        bail!("scenes.md has no scenes.routes_order table");
    }
    if fix_quotes {
        return fix_note_quotes(
            p,
            docs.sources
                .get("docs/translate/contracts/scenes.md")
                .map_or("", String::as_str),
        );
    }
    let current = current_translations(&all.text);
    let mut matched = 0;
    let mut note_hints = Vec::new();
    for line in &docs.routes_order {
        if let Some(w) = &want_name
            && w != &line.name
        {
            continue;
        }
        matched += 1;
        let scene_count = line.nodes.iter().map(|n| n.sid).collect::<BTreeSet<_>>().len();
        println!("{}\t{} nodes\t{} scenes", line.name, line.nodes.len(), scene_count);
        if want_name.is_some() {
            for node in &line.nodes {
                println!("  {}\t{}\t{}", node.order, node_scope_label(node), node.note);
            }
        }
        if check_notes || !fix_quotes {
            note_hints.extend(note_issues(line, &current));
        }
    }
    if let Some(w) = &want_name {
        ensure!(
            matched > 0,
            "unknown route line {w:?}; run `yu-translate routes` to list names"
        );
    }
    note_hints.sort_by_key(|hint| hint.contains("auto first/last quote is stale"));
    if !note_hints.is_empty() {
        println!("Route note review hints (non-blocking): {}", note_hints.len());
        for hint in note_hints.iter().take(60) {
            println!("  {hint}");
        }
        if note_hints.len() > 60 {
            println!("  … and {} more (use --check-notes to list all)", note_hints.len() - 60);
        }
    }
    if check_notes {
        for hint in &note_hints {
            eprintln!("note-hint: {hint}");
        }
    }
    Ok(0)
}

fn current_translations(rows: &[serde_json::Value]) -> BTreeMap<u32, Vec<(u32, String)>> {
    let mut map: BTreeMap<u32, BTreeMap<u32, String>> = BTreeMap::new();
    for row in rows {
        let key = crate::review::key(row);
        let Some(rest) = key.strip_prefix("word:s") else {
            continue;
        };
        let Some((sid, pc)) = rest.split_once(":pc") else {
            continue;
        };
        if let (Ok(s), Ok(p)) = (sid.parse::<u32>(), pc.parse::<u32>()) {
            map.entry(s)
                .or_default()
                .entry(p)
                .or_insert_with(|| val(row, "translation").to_owned());
        }
    }
    map.into_iter()
        .map(|(sid, pcs)| (sid, pcs.into_iter().collect()))
        .collect()
}

fn node_scope_label(node: &crate::review::documents::routes::RouteNode) -> String {
    if node.ranges.len() == 1 && node.ranges[0] == (0, u32::MAX) {
        return format!("s{}", node.sid);
    }
    let pcs = node
        .ranges
        .iter()
        .map(|(a, b)| {
            if a == b {
                format!("pc{a}")
            } else {
                format!("pc{a}–{b}")
            }
        })
        .collect::<Vec<_>>()
        .join("、");
    format!("s{}:{}", node.sid, pcs)
}

fn short_quote(text: &str, limit: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= limit {
        return trimmed.to_owned();
    }
    format!("{}…", trimmed.chars().take(limit).collect::<String>())
}

fn expected_auto_suffix(
    node: &crate::review::documents::routes::RouteNode,
    map: &BTreeMap<u32, Vec<(u32, String)>>,
) -> Option<String> {
    let entries = map.get(&node.sid)?;
    let mut pcs = Vec::new();
    for &(lo, hi) in &node.ranges {
        if lo == 0 && hi == u32::MAX {
            pcs.extend(entries.iter().map(|(pc, _)| *pc));
        } else {
            pcs.extend(
                entries
                    .iter()
                    .filter(|(pc, _)| lo <= *pc && *pc <= hi)
                    .map(|(pc, _)| *pc),
            );
        }
    }
    pcs.sort_unstable();
    pcs.dedup();
    let (&first, &last) = (pcs.first()?, pcs.last()?);
    let find = |pc: u32| entries.iter().find(|(p, _)| *p == pc).map_or("", |(_, t)| t.as_str());
    Some(format!(
        "本节点区间（首句 `word:s{}:pc{}`「{}」，末句 `word:s{}:pc{}`「{}」）",
        node.sid,
        first,
        short_quote(find(first), 28),
        node.sid,
        last,
        short_quote(find(last), 28)
    ))
}

fn fix_note_quotes(p: &Project, raw: &str) -> Result<i32> {
    let chains = crate::review::documents::routes::parse_chains(raw)?;
    let mut by_line: BTreeMap<usize, &crate::review::documents::routes::RouteNode> = BTreeMap::new();
    for line in &chains {
        for node in &line.nodes {
            by_line.insert(node.line, node);
        }
    }
    let all = p.all()?;
    let map = current_translations(&all.text);
    let mut replacements: Vec<(usize, String)> = Vec::new();
    for (zero_idx, raw_line) in raw.lines().enumerate() {
        let ln = zero_idx + 1;
        let Some(node) = by_line.get(&ln) else { continue };
        let Some(suffix) = expected_auto_suffix(node, &map) else {
            continue;
        };
        let note = node.note.as_str();
        let new_note = if let Some(pos) = note.find("本节点区间（首句 ") {
            let prefix = note[..pos].trim_end_matches(['；', ';', ' ']);
            if prefix.is_empty() {
                suffix
            } else {
                format!("{prefix}；{suffix}")
            }
        } else if note.starts_with("本段内容：从 `word:") {
            continue;
        } else {
            format!("{note}；{suffix}")
        };
        if new_note != note {
            let cells: Vec<_> = raw_line.trim().trim_matches('|').split('|').map(str::trim).collect();
            ensure!(cells.len() == 4, "route row line {ln} must have 4 cells");
            replacements.push((
                zero_idx,
                format!(
                    "| {} | {} | {} | {} |",
                    cells[0],
                    order_str(cells[1]),
                    cells[2],
                    new_note
                ),
            ));
        }
    }
    let count = replacements.len();
    if count == 0 {
        println!("route note quotes already match current manuscript (0 updated)");
        return Ok(0);
    }
    let mut lines: Vec<String> = raw.lines().map(str::to_owned).collect();
    for (zero_idx, new_row) in replacements {
        lines[zero_idx] = new_row;
    }
    let mut text = lines.join("\n");
    if raw.ends_with('\n') {
        text.push('\n');
    }
    crate::review::documents::routes::parse_chains(&text)?;
    let path = PathBuf::from(&p.root).join("docs/translate/contracts/scenes.md");
    crate::tools::replace(vec![(path, Some(text.into_bytes()))])?;
    println!("route note quotes updated: {count}");
    Ok(0)
}

fn order_str(s: &str) -> &str {
    s.trim().trim_matches('`')
}

fn note_issues(line: &RouteLine, map: &BTreeMap<u32, Vec<(u32, String)>>) -> Vec<String> {
    static AUTO: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"[；;]?(?:本节点区间（首句 .*|本段内容：从 `word:.*)$").unwrap());
    static JUMP: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"(后接|岔去|岔入|岔到)\s*`?s(\d+)").unwrap());
    static SELF_ROUTE: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"^(合欢|叶|凛音|梨香|菜月)(?:满 5 )?线").unwrap());

    let mut hints = Vec::new();
    let own_short = ["合欢", "叶", "凛音", "梨香", "菜月"]
        .iter()
        .find(|h| line.name.starts_with(**h))
        .copied();
    for (idx, node) in line.nodes.iter().enumerate() {
        let clean_body = AUTO.replace(&node.note, "");
        let body = clean_body.trim();
        if let (Some(own), Some(m)) = (own_short, SELF_ROUTE.captures(body)) {
            let claimed = &m[1];
            let Some(whole) = m.get(0) else { continue };
            let rest = &body[whole.end()..];
            if claimed != own && !rest.starts_with("／") {
                hints.push(format!(
                    "{} #{} (s{}): route note starts as 「{}线…」",
                    line.name, node.order, node.sid, claimed
                ));
            }
        }
        let mut next_sids = BTreeSet::new();
        for next in line.nodes.iter().skip(idx + 1).take(5) {
            next_sids.insert(next.sid);
        }
        for seg in body.split('。') {
            let mut masked = seg.to_owned();
            while let Some((open, close)) = innermost_parens(&masked) {
                masked.replace_range(open..close, "");
            }
            for cap in JUMP.captures_iter(&masked) {
                let Some(m) = cap.get(0) else { continue };
                let start = m.start();
                let pre: String = masked[..start].chars().rev().take(6).collect();
                if pre
                    .chars()
                    .any(|c| matches!(c, '不' | '未' | '非' | '别' | '若' | '选'))
                {
                    continue;
                }
                let target: u32 = cap[2].parse().unwrap_or(0);
                if target != node.sid && !next_sids.contains(&target) {
                    hints.push(format!(
                        "{} #{} (s{}): note says 「{}」 but nearby next nodes are {:?}",
                        line.name,
                        node.order,
                        node.sid,
                        m.as_str(),
                        next_sids.iter().take(4).copied().collect::<Vec<_>>()
                    ));
                }
            }
        }
        if node.note.contains("本节点区间（首句 ")
            && let Some(suffix) = expected_auto_suffix(node, map)
            && !suffix_matches(&node.note, &suffix, map)
        {
            hints.push(format!(
                "{} #{} (s{}): auto first/last quote is stale (run `yu-translate routes --fix-note-quotes`)",
                line.name, node.order, node.sid
            ));
        }
    }
    hints
}

fn innermost_parens(s: &str) -> Option<(usize, usize)> {
    let open = s.rfind('（')?;
    let close_rel = s[open..].find('）')?;
    Some((open, open + close_rel + '）'.len_utf8()))
}

fn suffix_matches(note: &str, canonical: &str, map: &BTreeMap<u32, Vec<(u32, String)>>) -> bool {
    if note.contains(canonical) {
        return true;
    }
    static PAIR: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"本节点区间（首句 (`[^`]+`)「([^」]*)」，末句 (`[^`]+`)「([^」]*)」）").unwrap()
    });
    let lookup = |key: &str| -> Option<&str> {
        let rest = key.trim_matches('`').strip_prefix("word:s")?;
        let (sid, pc) = rest.split_once(":pc")?;
        let sid: u32 = sid.parse().ok()?;
        let pc: u32 = pc.parse().ok()?;
        map.get(&sid)?.iter().find(|(p, _)| *p == pc).map(|(_, t)| t.as_str())
    };
    let is_prefix = |quote: &str, full: Option<&str>| {
        let Some(cur) = full else { return false };
        if let Some(prefix) = quote.strip_suffix('…') {
            cur.starts_with(prefix)
        } else {
            quote == cur
        }
    };
    match PAIR.captures(note) {
        Some(c) => is_prefix(&c[2], lookup(&c[1])) && is_prefix(&c[4], lookup(&c[3])),
        None => false,
    }
}
