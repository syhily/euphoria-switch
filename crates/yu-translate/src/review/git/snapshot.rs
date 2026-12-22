use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use anyhow::Context;
use anyhow::Result;
use anyhow::ensure;

use crate::review::Options;
use crate::review::SCENES;
use crate::review::documents;
use crate::review::git::core::blobs;
use crate::review::git::core::bytes;
use crate::review::proposals;

pub fn paths(opt: &Options, base: &str) -> Result<Vec<String>> {
    let mut paths = std::collections::BTreeSet::new();
    let mut commands = vec![
        vec!["diff", "--name-only", "-z", "--no-renames", base, "--"],
        vec!["ls-files", "-z", "--others", "--exclude-standard", "--"],
    ];
    if opt.pr.is_some() || opt.full || opt.paths.iter().any(|p| p == SCENES) {
        commands.push(vec!["ls-files", "-z", "--"]);
    }
    for mut args in commands {
        args.extend(opt.paths.iter().map(String::as_str));
        for file in std::str::from_utf8(&bytes(&opt.root, &args)?)?.split('\0') {
            if opt.pr.is_some() && !proposals::manuscript(file) {
                continue;
            }
            if file.ends_with(".jsonl") && !file.ends_with(".human.jsonl") && !file.ends_with(".jp.jsonl") {
                paths.insert(file.to_owned());
            }
        }
    }
    Ok(paths.into_iter().collect())
}

pub fn snapshot(root: &Path, revision: &str, dirs: &[&str]) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut args = vec!["ls-tree", "-rz", revision, "--"];
    args.extend(dirs);
    let mut names = Vec::new();
    let mut hashes = vec![];
    for line in std::str::from_utf8(&bytes(root, &args)?)?.split('\0') {
        let Some((info, file)) = line.split_once('\t') else {
            continue;
        };
        if !file.ends_with(".jsonl") || file.ends_with(".human.jsonl") {
            continue;
        }
        names.push(file.to_owned());
        writeln!(
            &mut hashes,
            "{}",
            info.split_whitespace().last().context("missing blob")?
        )?;
    }
    blobs(root, revision, names, hashes)
}

pub fn export_translation(root: &Path, rev: Option<&str>, dest: &Path) -> Result<()> {
    let mut args = match rev {
        None => vec!["ls-files", "--stage", "-z"],
        Some(id) => vec!["ls-tree", "-rz", id],
    };
    args.extend(["--", documents::CONTRACTS, "localization/translate", "switch/translate"]);
    let legacy: Vec<_> = documents::legacy_files().collect();
    if let Some(id) = rev
        && bytes(root, &["ls-tree", id, "--", documents::CONTRACTS])?.is_empty()
    {
        args.extend(legacy.iter().map(String::as_str));
    }
    let mut entries = vec![];
    let mut hashes = vec![];
    for record in std::str::from_utf8(&bytes(root, &args)?)?.split_terminator('\0') {
        let (info, path) = record.split_once('\t').context("invalid Git entry")?;
        if (path.starts_with("localization/translate/") || path.starts_with("switch/translate/"))
            && path.ends_with(".md")
        {
            continue;
        }
        let fields: Vec<_> = info.split_whitespace().collect();
        ensure!(
            matches!(fields.first(), Some(&"100644" | &"100755"))
                && fields.len() == 3
                && path.split('/').all(|p| !matches!(p, "" | ".." | ".")),
            "only regular files are supported: {path}"
        );
        ensure!(rev.is_some() || fields[2] == "0", "unmerged path: {path}");
        let out_rel = path
            .strip_prefix("switch/translate/")
            .map_or_else(|| path.to_owned(), |rest| format!("localization/translate/{rest}"));
        entries.push((path.to_owned(), out_rel));
        writeln!(hashes, "{}", fields[if rev.is_some() { 2 } else { 1 }])?;
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let src_paths: Vec<_> = entries.iter().map(|(src, _)| src.clone()).collect();
    let mut files = blobs(root, rev.unwrap_or("staging area"), src_paths, hashes)?;
    for (src, out_rel) in entries {
        let data = files
            .remove(&src)
            .with_context(|| format!("missing exported blob for {src}"))?;
        let file = dest.join(out_rel);
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(file, data)?;
    }
    Ok(())
}

pub(in crate::review) fn touched_review(root: &Path, from: &str, to: &str) -> Result<bool> {
    Ok(!bytes(
        root,
        &[
            "diff",
            "--name-only",
            "-z",
            from,
            to,
            "--",
            "localization/translate",
            "switch/translate",
            documents::CONTRACTS,
        ],
    )?
    .is_empty())
}
