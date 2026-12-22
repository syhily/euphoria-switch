use std::collections::BTreeMap;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use anyhow::ensure;
use serde_json::Value;

use crate::review::Rows;
use crate::review::field;
use crate::review::key;
use crate::review::parse_rows;
use crate::review::write;

pub mod gate;
mod layout;
pub mod merge;
pub mod names;
pub mod normalize;
pub(crate) use normalize::spacing_needed;

mod proof;
pub mod qa;
pub mod quotes;
pub mod routes;
pub mod scan;
pub mod split;
pub mod validate;

pub const HELP: &str = "yu-translate validate    data integrity, name tags, punctuation registration, and ruby\nyu-translate rules       terminology rules and related translations\nyu-translate sync-names  sync v2 character name tags and recognition marks\nyu-translate layout      full paragraph layout and font checks\nyu-translate qa          quality report, duplicate translations, decision consistency\nyu-translate split       split text*.jsonl or check scenes\nyu-translate merge       export, compare, decide, apply, and progress\nyu-translate normalize   normalize punctuation and CJK/Latin spacing\nyu-translate scan        special expressions and multi-version divergence\nyu-translate routes      list character route chains (personality lines) and their scene scopes\nyu-translate quotes      check or refresh <!-- yu:q ... --> quote markers from current manuscript\nrun yu-translate <command> --help for options";

pub struct Project {
    pub root: PathBuf,
    pub input: PathBuf,
    pub reports: PathBuf,
    pub checks_fallback: Option<String>,
}
impl Project {
    fn catalog(&self) -> Result<crate::terms::Catalog> {
        Ok(self.documents()?.catalog)
    }
    fn documents(&self) -> Result<crate::review::documents::Index> {
        let mut docs = match &self.checks_fallback {
            Some(fallback) => crate::review::documents::Index::load_partial(&self.root, fallback)?,
            None => crate::review::documents::Index::load(&self.root)?,
        };
        docs.contract.load_bindings(&self.input)?;
        Ok(docs)
    }
    pub fn scene(&self, sid: u32, suffix: &str) -> PathBuf {
        self.input.join(format!("scenes/s{sid}{suffix}.jsonl"))
    }
    pub fn group(&self, name: &str, suffix: &str) -> PathBuf {
        self.input.join(name).join(format!("{name}{suffix}.jsonl"))
    }
    pub fn decisions(&self, sid: u32) -> PathBuf {
        self.reports.join(format!("merge/decisions/s{sid}.jsonl"))
    }
    fn ids(&self) -> Result<Vec<u32>> {
        ids(&self.input.join("scenes"))
    }
    pub fn all(&self) -> Result<Corpus> {
        let mut text = Vec::new();
        let mut jp = BTreeMap::new();
        let mut seen = HashSet::new();
        let ids = self.ids()?;
        ensure!(!ids.is_empty(), "scene files not found");
        for &sid in &ids {
            let entries = read(&self.scene(sid, ""))?;
            for row in &entries {
                ensure!(
                    seen.insert(key(row).to_owned()),
                    "s{sid} duplicate key across scenes {}",
                    key(row)
                );
            }
            text.extend(entries);
            for (k, j) in field(read(&self.scene(sid, ".jp"))?, "japanese") {
                ensure!(jp.insert(k.clone(), j).is_none(), "duplicate Japanese key {k}");
            }
        }
        Ok(Corpus { text, jp, ids })
    }
}
pub struct Corpus {
    pub text: Rows,
    jp: BTreeMap<String, String>,
    ids: Vec<u32>,
}

struct Versions {
    text: Rows,
    jp: BTreeMap<String, String>,
    human: BTreeMap<String, String>,
}
impl Versions {
    fn load(path: impl Fn(&str) -> PathBuf) -> Result<Self> {
        let aux = path("").file_stem().is_some_and(|s| s == "choices" || s == "literals");
        Ok(Self {
            text: read(&path(""))?,
            jp: field(read(&path(".jp"))?, if aux { "text" } else { "japanese" }),
            human: field(read(&path(".human"))?, if aux { "text" } else { "human" }),
        })
    }
    fn entries(&self) -> impl Iterator<Item = (&Value, &str, &str, &str)> {
        self.text.iter().map(|r| {
            (
                r,
                get(&self.jp, key(r)),
                val(r, "translation"),
                get(&self.human, key(r)),
            )
        })
    }
}
pub fn dice(a: &str, b: &str) -> f64 {
    fn pairs(s: &str) -> HashSet<(char, char)> {
        s.chars().zip(s.chars().skip(1)).collect()
    }
    let (a, b) = (pairs(a), pairs(b));
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    2.0 * a.intersection(&b).count() as f64 / (a.len() + b.len()) as f64
}
fn ids(dir: &Path) -> Result<Vec<u32>> {
    crate::scene_files(dir)
        .map_err(anyhow::Error::msg)?
        .iter()
        .map(|p| Ok(p.file_stem().unwrap().to_str().unwrap()[1..].parse()?))
        .collect()
}
pub fn read(path: &Path) -> Result<Rows> {
    let rows = parse_rows(
        &fs::read(path).with_context(|| path.display().to_string())?,
        &path.display().to_string(),
    )?;
    ensure!(
        rows.iter().all(|r| !key(r).trim().is_empty()),
        "{}: empty key",
        path.display()
    );
    Ok(rows)
}
fn val<'a>(row: &'a Value, field: &str) -> &'a str {
    row[field].as_str().unwrap_or("")
}
fn get<'a>(map: &'a BTreeMap<String, String>, k: &str) -> &'a str {
    map.get(k).map_or("", String::as_str)
}
fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
pub fn save(path: &Path, data: &str) -> Result<()> {
    write(path, Some(data.as_bytes()))
}
fn flag(args: &mut Vec<String>, name: &str) -> bool {
    if let Some(i) = args.iter().position(|a| a == name) {
        args.remove(i);
        true
    } else {
        false
    }
}
fn option(args: &mut Vec<String>, name: &str) -> Result<Option<String>> {
    let Some(i) = args.iter().position(|a| a == name) else {
        return Ok(None);
    };
    ensure!(
        args.get(i + 1).is_some_and(|v| !v.starts_with("--")),
        "{name} requires a parameter"
    );
    args.remove(i);
    Ok(Some(args.remove(i)))
}
pub fn changes(files: Vec<(PathBuf, Vec<u8>)>) -> Result<()> {
    replace(files.into_iter().map(|(p, b)| (p, Some(b))).collect())
}

pub fn replace(files: Vec<(PathBuf, Option<Vec<u8>>)>) -> Result<()> {
    let mut pending = Vec::new();
    for (path, bytes) in files {
        ensure!(!path.is_symlink(), "refusing to write symlink {}", path.display());
        let old = if path.exists() { Some(fs::read(&path)?) } else { None };
        if old != bytes {
            pending.push((path, old, bytes));
        }
    }
    for (i, (path, _, bytes)) in pending.iter().enumerate() {
        if let Err(err) = write(path, bytes.as_deref()) {
            for (p, old, _) in pending[..i].iter().rev() {
                write(p, old.as_deref())?;
            }
            return Err(err);
        }
    }
    Ok(())
}

pub fn run(cmd: &str, args: impl Iterator<Item = String>) -> Result<i32> {
    let mut args: Vec<_> = args.collect();
    if args.iter().any(|s| s == "--help" || s == "-h") {
        let usage = match cmd {
            "validate" => {
                "[--strict] [--mark M]... [--source-mark M]...\n    [--ruby-open S] [--ruby-mid S] [--ruby-close S] [--two-part-separator S]"
            }
            "sync-names" => "validate external name tags first, then sync from characters.jsonl",
            "rules" => {
                "--check compares the working tree with rules (all violations exit 1); --staged checks the Git staging area against HEAD and only fails on new violations; --strict (implied by --staged --check) also requires YU_TRANSLATE_CONFIRM for relaxed or removed rules"
            }
            "layout" => "--check [--output DIR] [--font NAME] [--size PX --width PX --height PX --leading PX]",
            "qa" => "[--strict] [--output DIR]",
            "split" => "check only by default; --apply writes scenes/",
            "normalize" => "check only by default",
            "scan" => "multiple SIDs are discrete scenes",
            "routes" => "[--name NAME] [--check-notes | --fix-note-quotes]",
            "quotes" => "[--check | --write]",
            "merge" => {
                "<subcommand>\n  dump SID [END]                        three-version comparison\n  export SID [END] | export --todo      export comparison text\n  scan SID [END]                        name/number/symbol check\n  proof negation|direction [SID [END]]  negation/causative/passive check\n  decide SID < decisions.tsv            replace decisions for scene\n  apply [SID [END]] [--check]           apply decisions; --check previews only\n  progress SID mt|hu|mix [note]         record review progress"
            }
            _ => bail!("unknown command {cmd}"),
        };
        println!(
            "yu-translate {cmd} {usage}\ngeneral options: --input DIR translation directory; --reports DIR report root (default target/review)"
        );
        return Ok(0);
    }
    let here = std::env::current_dir()?;
    let root = here
        .ancestors()
        .find(|p| p.join("localization/translate").is_dir())
        .unwrap_or(&here);
    let project = Project {
        root: root.into(),
        checks_fallback: None,
        input: option(&mut args, "--input")?.map_or_else(|| root.join("localization/translate"), PathBuf::from),
        reports: option(&mut args, "--reports")?.map_or_else(|| root.join("target/review"), PathBuf::from),
    };
    match cmd {
        "validate" => validate::run(&project, args),
        "sync-names" => names::run(&project, args),
        "rules" => qa::rules(&project, args),
        "layout" => layout::run(&project, args),
        "qa" => qa::run(&project, args),
        "split" => split::run(&project, args),
        "normalize" => normalize::run(&project, args),
        "merge" => merge::run(&project, args),
        "scan" => scan::run(&project, args),
        "routes" => routes::run(&project, args),
        "quotes" => quotes::run(&project, args),
        _ => bail!("unknown command {cmd}"),
    }
}
