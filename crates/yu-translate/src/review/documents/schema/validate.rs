use std::collections::BTreeMap;
use std::collections::BTreeSet;

use anyhow::Result;
use anyhow::ensure;
use pulldown_cmark::Event;
use pulldown_cmark::Options;
use pulldown_cmark::Parser;
use pulldown_cmark::Tag;

use crate::review::documents::schema::cells;
use crate::review::documents::schema::declarations;
use crate::review::documents::schema::examples;
use crate::review::documents::schema::slug;
use crate::review::documents::schema::table::table;
use crate::review::documents::source_path;

pub fn validate(sources: &BTreeMap<String, String>) -> Result<()> {
    let mut errors = vec![];
    let speakers: Vec<_> = sources[&source_path("voices.md")]
        .lines()
        .filter_map(cells)
        .filter(|c| c.len() == 5 && c[0] != "角色" && !c[0].starts_with('-'))
        .map(|c| c[0])
        .collect();
    for (file, raw) in sources {
        let name = file.rsplit('/').next().unwrap_or("");
        let mut expected = declarations(name, &speakers);
        let marked = !expected.is_empty();
        let lines: Vec<_> = raw.lines().collect();
        if !raw.starts_with("# ") || lines.iter().filter(|l| l.starts_with("# ")).count() != 1 || lines.len() < 3 {
            errors.push(format!("{file}:1 [TR100] requires a unique level-1 heading and body"));
        }
        let offsets: Vec<_> = std::iter::once(0)
            .chain(raw.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        let mut starts = BTreeSet::new();
        let mut comments = BTreeSet::new();
        for (event, span) in Parser::new_ext(raw, Options::ENABLE_TABLES).into_offset_iter() {
            let i = offsets.partition_point(|&n| n <= span.start) - 1;
            match event {
                Event::Start(Tag::Table(_)) => {
                    starts.insert(i);
                }
                Event::Html(_) => {
                    comments.insert(i);
                }
                Event::Start(Tag::Link { dest_url, .. }) if !dest_url.contains("://") => {
                    let (target, anchor) = dest_url.split_once('#').unwrap_or((&dest_url, ""));
                    let source = match target {
                        "" => Some(raw.as_str()),
                        p => sources.get(&source_path(p)).map(String::as_str),
                    };
                    if !source.is_some_and(|s| {
                        anchor.is_empty()
                            || s.lines()
                                .any(|l| l.starts_with('#') && slug(l.trim_start_matches('#').trim()) == anchor)
                    }) {
                        errors.push(format!("{file}:{} [TR130] broken link {dest_url}", i + 1));
                    }
                }
                _ => (),
            }
        }
        let mut active = None;
        for (i, &line) in lines.iter().enumerate() {
            let at = format!("{file}:{}", i + 1);
            if line.contains(['\u{200b}', '\u{200c}', '\u{200d}', '\u{feff}', '\0'])
                || line.starts_with("<<<<<<<")
                || line.starts_with("=======")
                || line.starts_with(">>>>>>>")
            {
                errors.push(format!("{at} zero-width character or merge-conflict marker"));
            }
            if let Some(id) = line.strip_prefix("<!-- yu:table ").and_then(|s| s.strip_suffix(" -->")) {
                if active.is_some() || !comments.contains(&i) {
                    errors.push(format!("{at} [TR110] declaration nested or hidden by Markdown"));
                }
                if let Some(header) = expected.remove(id) {
                    active = Some((i + 1, header));
                } else {
                    errors.push(format!("{at} [TR111] unknown or duplicate declaration {id}"));
                }
            } else if line == "<!-- yu:end -->" {
                if let Some((begin, header)) = active.take() {
                    table(&lines, begin, i, header, &starts, file, &mut errors);
                } else {
                    errors.push(format!("{at} [TR112] extra yu:end"));
                }
                if !comments.contains(&i) {
                    errors.push(format!("{at} [TR113] blank line required before end marker"));
                }
            } else if line.trim_start().starts_with("<!-- yu:")
                || (active.is_none() && marked && (line.trim().starts_with('|') || starts.contains(&i)))
            {
                errors.push(format!("{at} [TR114] undeclared table or invalid marker"));
            }
        }
        if active.is_some() {
            errors.push(format!("{file} [TR115] missing yu:end"));
        }
        for id in expected.keys() {
            errors.push(format!("{file} [TR116] missing yu:table {id}"));
        }
        if name == "examples.md" {
            examples(raw, &speakers, &mut errors);
        }
    }
    ensure!(
        errors.is_empty(),
        "Markdown contract errors ({}):\n{}",
        errors.len(),
        errors.into_iter().take(30).collect::<Vec<_>>().join("\n")
    );
    Ok(())
}
