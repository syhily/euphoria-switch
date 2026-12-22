use std::collections::BTreeSet;
use std::collections::HashMap;
use std::path::Path;

use anyhow::Context;
use anyhow::Result;
use anyhow::ensure;
use serde_json::Value;

use crate::review::documents::Index;
use crate::review::export_translation;
use crate::review::field;
use crate::review::git_text;
use crate::review::hash;
use crate::review::key;
use crate::tools::Corpus;
use crate::tools::Project;
use crate::tools::flag;
use crate::tools::get;
use crate::tools::option;
use crate::tools::read;
use crate::tools::val;
use crate::tools::validate;

struct Snapshot {
    _dir: tempfile::TempDir,
    project: Project,
}
impl Snapshot {
    fn read(root: &Path, rev: Option<&str>, checks_fallback: Option<String>) -> Result<Self> {
        let dir = tempfile::tempdir()?;
        export_translation(root, rev, dir.path())?;
        let project = Project {
            root: dir.path().into(),
            checks_fallback,
            input: dir.path().join("localization/translate"),
            reports: dir.path().join("reports"),
        };
        Ok(Self { _dir: dir, project })
    }
}
struct Draft {
    docs: Index,
    corpus: Corpus,
    issues: BTreeSet<String>,
}
impl Draft {
    fn load(p: &Project, baseline: bool) -> Result<Self> {
        let mut docs = if let Some(fallback) = &p.checks_fallback {
            Index::load_partial(&p.root, fallback)?
        } else if baseline {
            Index::load_baseline(&p.root)?
        } else {
            Index::load(&p.root)?
        };
        docs.contract.load_bindings(&p.input)?;
        let mut corpus = p.all()?;
        let mut issues = BTreeSet::new();
        if !baseline {
            docs.check_samples(&corpus.text)?;
            docs.catalog.audit(&corpus.jp)?;
        }
        let mut extra = vec![];
        for name in crate::GROUPS {
            let rows = read(&p.group(name, ""))?;
            if name != "characters" {
                let jp = field(read(&p.group(name, ".jp"))?, "text");
                corpus.jp.extend(jp);
                extra.extend(rows);
            }
        }
        if !baseline {
            let mut sites = read(&p.group("characters", ""))?;
            sites.extend(extra.iter().cloned());
            docs.audit_references(&corpus.text, &corpus.jp, &sites)?;
        }
        for issue in validate::validate(p, &corpus, vec![])?.issues {
            if issue.severity == "hard" {
                issues.insert(issue.line().trim().into());
            }
        }
        for link in docs.mismatches(&corpus.text) {
            issues.insert(format!("exact replay {} {}", link.title, link.keys.join("、")));
        }
        corpus.text.extend(extra);
        ensure!(
            corpus.text.len() == corpus.jp.len() && corpus.text.iter().all(|r| corpus.jp.contains_key(key(r))),
            "Japanese and manuscript keys differ"
        );
        Ok(Self { docs, corpus, issues })
    }
    fn verdict(&self, r: &Value) -> (BTreeSet<String>, BTreeSet<String>) {
        let k = key(r);
        let jp = get(&self.corpus.jp, k);
        let t = val(r, "translation");
        let mut errors = BTreeSet::new();
        let mut rules = BTreeSet::new();
        for f in self.docs.catalog.evaluate(k, jp, t) {
            if f.violation && f.level.blocking() {
                errors.insert(f.message());
            }
            rules.insert(format!("{} {} {}", f.id(), f.message(), f.reason));
        }
        for (id, spec) in self.docs.contract.check(k, t, jp) {
            if spec.block {
                errors.insert(format!("{id} {}", spec.title));
            }
            rules.insert(format!("{id} {} {}", spec.block, spec.action));
        }
        (errors, rules)
    }
}
fn compare(current: &Draft, base: Option<&Draft>, strict: bool) -> Result<i32> {
    let mut failures = current.issues.clone();
    let mut affected = vec![];
    let mut risks = vec![];
    let mut changed = true;
    let current_rows: HashMap<&str, &Value> = current.corpus.text.iter().map(|r| (key(r), r)).collect();
    let mut previous = HashMap::new();
    if let Some(old) = base {
        previous.extend(old.corpus.text.iter().map(|r| (key(r), r)));
        let before = old.docs.inventory();
        let after = current.docs.inventory();
        changed = before != after || current.docs.contract.bindings != old.docs.contract.bindings;
        risks = after.compare(&before);
        failures.retain(|s| !old.issues.contains(s));
    }
    for r in &current.corpus.text {
        let k = key(r);
        let prev = previous.get(k);
        let same =
            prev.is_some_and(|v| *v == r) && base.is_some_and(|b| b.corpus.jp.get(k) == current.corpus.jp.get(k));
        let origin_changed = current.docs.catalog.landings.get(k).is_some_and(|origins| {
            origins.iter().any(|(src, _)| {
                let now = current_rows.get(src.as_str()).copied();
                let old = previous.get(src.as_str()).copied();
                now != old || base.is_none_or(|b| b.corpus.jp.get(src) != current.corpus.jp.get(src))
            })
        });
        if !changed && same && !origin_changed {
            continue;
        }
        let (errors, rules) = current.verdict(r);
        let (prior, old_rules) = base.zip(prev).map_or_default(|(b, row)| b.verdict(row));
        if rules != old_rules {
            affected.push(k);
        }
        for error in errors.difference(&prior) {
            failures.insert(format!("{k} · {error}"));
        }
    }
    if base.is_some() {
        let scenes = affected
            .iter()
            .filter_map(|k| k.split(':').nth(1))
            .collect::<BTreeSet<_>>();
        println!(
            "Terminology and mechanical decisions affect {} scenes, {} entries: {}",
            scenes.len(),
            affected.len(),
            affected.iter().take(12).copied().collect::<Vec<_>>().join("、")
        );
    }
    for risk in &risks {
        eprintln!("[TR401] {risk}");
    }
    let mut failed = !failures.is_empty();
    if !failures.is_empty() {
        let label = if base.is_some() { "new violations" } else { "violations" };
        let message = format!(
            "{label} {} items:\n{}",
            failures.len(),
            failures.iter().take(20).cloned().collect::<Vec<_>>().join("\n")
        );
        println!("{message}");
    }
    if strict && !risks.is_empty() {
        let token = &hash(serde_json::to_string(&risks)?.as_bytes())[..16];
        if std::env::var("YU_TRANSLATE_CONFIRM").as_deref() != Ok(token) {
            eprintln!(
                "Constraints were removed or relaxed (deleted/renamed rules, lowered levels, changed terminology, or any edit to a context override's translation column also requires confirmation; keep the translation column unchanged when only editing its reason). After review, set YU_TRANSLATE_CONFIRM={token} git commit … for this commit only"
            );
            failed = true;
        }
    }
    Ok(i32::from(failed))
}

pub fn run(p: &Project, mut args: Vec<String>) -> Result<i32> {
    let check = flag(&mut args, "--check");
    let strict = flag(&mut args, "--strict");
    let staged = flag(&mut args, "--staged");
    let diff = option(&mut args, "--diff")?;
    ensure!(
        args.is_empty() && (check || diff.is_some()) && !(staged && p.input != p.root.join("localization/translate")),
        "rules --check [--strict] [--staged] or rules --diff REV [--staged]"
    );
    let index = staged
        .then(|| Snapshot::read(&p.root, None, p.checks_fallback.clone()))
        .transpose()?;
    let draft = Draft::load(index.as_ref().map_or(p, |s| &s.project), false)?;
    let revision = diff.as_deref().or_else(|| (staged || strict).then_some("HEAD"));
    let baseline = if let Some(rev) = revision {
        let id = git_text(
            &p.root,
            &[
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{rev}^{{commit}}"),
            ],
        )?;
        let old = Snapshot::read(&p.root, Some(&id), p.checks_fallback.clone())?;
        Some(Draft::load(&old.project, true).context("cannot compile comparison baseline")?)
    } else {
        None
    };
    compare(&draft, baseline.as_ref(), strict)
}
