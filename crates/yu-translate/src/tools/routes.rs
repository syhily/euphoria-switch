mod notes;

use std::collections::BTreeSet;

use anyhow::Result;
use anyhow::bail;
use anyhow::ensure;

use crate::tools::Project;
use crate::tools::flag;
use crate::tools::option;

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
        let raw = docs
            .sources
            .get("docs/translate/contracts/scenes.md")
            .map_or("", String::as_str);
        return notes::fix_note_quotes(p, raw);
    }

    let current = notes::current_translations(&all.text);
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
                println!("  {}\t{}\t{}", node.order, node.scope_label(), node.note);
            }
        }
        note_hints.extend(notes::note_issues(line, &current));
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
