use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use anyhow::ensure;
use regex::Regex;

use crate::review::key;
use crate::tools::Project;
use crate::tools::flag;
use crate::tools::val;

pub fn run(p: &Project, mut args: Vec<String>) -> Result<i32> {
    let write_mode = flag(&mut args, "--write");
    let check_mode = flag(&mut args, "--check");
    ensure!(!write_mode || !check_mode, "quotes [--check | --write]");
    ensure!(args.is_empty(), "quotes [--check | --write]");

    let all = p.all()?;
    let mut by_scene: BTreeMap<u32, Vec<(u32, String)>> = BTreeMap::new();
    for row in &all.text {
        let k = key(row);
        let Some(rest) = k.strip_prefix("word:s") else { continue };
        let Some((sid, pc)) = rest.split_once(":pc") else {
            continue;
        };
        if let (Ok(s), Ok(pc_num)) = (sid.parse::<u32>(), pc.parse::<u32>()) {
            by_scene
                .entry(s)
                .or_default()
                .push((pc_num, val(row, "translation").to_owned()));
        }
    }
    for list in by_scene.values_mut() {
        list.sort_by_key(|(pc, _)| *pc);
        list.dedup_by_key(|(pc, _)| *pc);
    }

    let mut files = Vec::new();
    let top_dir = p.root.join("docs/translate");
    let contracts_dir = top_dir.join("contracts");
    for dir in [&top_dir, &contracts_dir] {
        ensure!(dir.is_dir(), "missing docs directory: {}", dir.display());
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)?
            .filter_map(|e| e.ok().map(|item| item.path()))
            .filter(|path| path.extension().is_some_and(|ext| ext == "md"))
            .collect();
        entries.sort();
        files.extend(entries);
    }

    let tag_re =
        Regex::new(r"<!--\s*yu:q\s+([^>]+?)\s*-->(.*?)<!--\s*/yu:q\s*-->").expect("static regex pattern is valid");
    let mut pending: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    let mut total = 0usize;
    let mut mismatched = 0usize;
    let mut updated = 0usize;

    for path in files {
        let raw = std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
        let mut out = String::with_capacity(raw.len());
        let mut last = 0usize;
        let mut dirty = false;
        let code_spans = fenced_code_ranges(&raw);
        for cap in tag_re.captures_iter(&raw) {
            let Some(whole) = cap.get(0) else {
                continue;
            };
            if code_spans
                .iter()
                .any(|(start, end)| *start <= whole.start() && whole.end() <= *end)
            {
                continue;
            }
            let spec = cap[1].trim();
            let body = cap[2].to_owned();
            let expected_text = resolve_spec(spec, &by_scene)?;
            let wrapped = wrap_like(&body, &expected_text);
            total += 1;
            if body != wrapped {
                mismatched += 1;
                dirty = true;
                let line_no = raw[..whole.start()].bytes().filter(|b| *b == b'\n').count() + 1;
                let rel = path.strip_prefix(&p.root).unwrap_or(&path).display();
                if write_mode {
                    println!("{rel}:{line_no}: updated {spec}");
                    updated += 1;
                } else {
                    println!("{rel}:{line_no}: {spec} quote mismatch\n  doc: {body}\n  cur: {wrapped}");
                }
            }
            out.push_str(&raw[last..whole.start()]);
            out.push_str(&format!("<!-- yu:q {spec} -->{wrapped}<!-- /yu:q -->"));
            last = whole.end();
        }
        out.push_str(&raw[last..]);
        if dirty && write_mode {
            pending.push((path, out.into_bytes()));
        }
    }

    if write_mode && !pending.is_empty() {
        crate::tools::replace(pending.into_iter().map(|(path, bytes)| (path, Some(bytes))).collect())?;
    }
    if write_mode {
        println!("marked quotes updated: {updated} (checked {total})");
        return Ok(0);
    }
    println!("marked quotes checked: {total}, mismatched: {mismatched}");
    Ok(i32::from(mismatched > 0))
}

fn wrap_like(body: &str, expected: &str) -> String {
    let trimmed = body.trim();
    if trimmed.starts_with('「') && trimmed.ends_with('」') {
        format!("「{expected}」")
    } else if trimmed.starts_with('“') && trimmed.ends_with('”') {
        format!("“{expected}”")
    } else if trimmed.starts_with('`') && trimmed.ends_with('`') && !expected.contains('`') {
        format!("`{expected}`")
    } else {
        expected.to_owned()
    }
}

fn resolve_spec(spec: &str, by_scene: &BTreeMap<u32, Vec<(u32, String)>>) -> Result<String> {
    let spec = spec.trim().replace('`', "");
    let Some(rest) = spec.strip_prefix('s') else {
        bail!("quote spec must look like s375:pc56: {spec:?}")
    };
    let Some((sid_str, pc_part)) = rest.split_once(':') else {
        bail!("quote spec missing :pc: {spec:?}")
    };
    let sid: u32 = sid_str.parse().with_context(|| format!("invalid scene in {spec:?}"))?;
    let pc_clean = pc_part.replace("pc", "");
    let Some((a_str, b_str)) = split_range(&pc_clean) else {
        let pc: u32 = pc_clean.parse().with_context(|| format!("invalid pc in {spec:?}"))?;
        let entries = by_scene
            .get(&sid)
            .with_context(|| format!("no word entries for scene s{sid}"))?;
        let Some((_, text)) = entries.iter().find(|(p, _)| *p == pc) else {
            bail!("coordinate not found in word entries: word:s{sid}:pc{pc}")
        };
        return Ok(text.clone());
    };
    let a: u32 = a_str
        .parse()
        .with_context(|| format!("invalid range start in {spec:?}"))?;
    let b: u32 = b_str
        .parse()
        .with_context(|| format!("invalid range end in {spec:?}"))?;
    ensure!(a <= b && b - a <= 1000, "invalid quote pc range in {spec:?}");
    let entries = by_scene
        .get(&sid)
        .with_context(|| format!("no word entries for scene s{sid}"))?;
    let parts: Vec<&str> = entries
        .iter()
        .filter(|(pc, _)| a <= *pc && *pc <= b)
        .map(|(_, t)| t.as_str())
        .collect();
    ensure!(!parts.is_empty(), "quote range matches no word entries: {spec:?}");
    Ok(parts.concat())
}

fn split_range(s: &str) -> Option<(&str, &str)> {
    for sep in ['–', '~', '-'] {
        if let Some((a, b)) = s.split_once(sep) {
            return Some((a, b));
        }
    }
    None
}

fn fenced_code_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut fence: Option<(usize, usize, char, usize)> = None;
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let marker: String = trimmed.chars().take_while(|c| *c == '`' || *c == '~').collect();
        if marker.len() >= 3
            && marker
                .chars()
                .all(|c| c == marker.as_str()[0..1].chars().next().unwrap_or('`'))
        {
            let ch = marker.chars().next().unwrap_or('`');
            if let Some((start, _, open_ch, open_len)) = fence {
                if ch == open_ch && marker.len() >= open_len && trimmed[marker.len()..].trim().is_empty() {
                    ranges.push((start, offset + line.len()));
                    fence = None;
                }
            } else {
                fence = Some((offset, line.len(), ch, marker.len()));
            }
        }
        offset += line.len();
    }
    if let Some((start, _, _, _)) = fence {
        ranges.push((start, text.len()));
    }
    ranges
}
