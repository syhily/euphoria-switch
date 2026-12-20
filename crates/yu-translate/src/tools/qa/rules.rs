use anyhow::Context;
use anyhow::Result;
use anyhow::ensure;

use crate::review::field;
use crate::review::key;
use crate::tools::Project;
use crate::tools::gate;
use crate::tools::get;
use crate::tools::option;
use crate::tools::qa::reports;
use crate::tools::read;
use crate::tools::val;

pub(crate) fn rules(p: &Project, mut args: Vec<String>) -> Result<i32> {
    if let Some(k) = option(&mut args, "--explain")? {
        ensure!(args.is_empty(), "rules --explain KEY");
        let docs = p.documents()?;
        let catalog = &docs.catalog;
        let mut c = p.all()?;
        for group in ["choices", "literals"] {
            c.text.extend(read(&p.group(group, ""))?);
            c.jp.extend(field(read(&p.group(group, ".jp"))?, "text"));
        }
        let terms = catalog.terms();
        let row = |key_id: &str| {
            c.text
                .iter()
                .find(|r| key(r) == key_id)
                .with_context(|| format!("entry not found: {key_id}"))
        };
        let text = val(row(&k)?, "translation");
        let jp = get(&c.jp, &k);
        println!("{k}\nJapanese: {jp}\nTranslation: {text}");
        for f in catalog.evaluate(&k, jp, text) {
            for t in terms
                .iter()
                .filter(|t| t["source"] == f.source && t["doc"] != f.doc && f.level != crate::terms::Level::Hard)
            {
                println!("Default: {} → {} · {}", f.source, val(t, "expected"), val(t, "doc"));
            }
            println!("{} · {} · {} · {}", f.verdict, f.message(), f.reason, f.doc);
        }
        for (target, origins) in &catalog.landings {
            if origins.iter().any(|(src, _)| src == &k) {
                let landing = row(target)?;
                ensure!(
                    landing["line"].is_u64() && landing["line"] == row(&k)?["line"],
                    "cross-entry targets are not on the same line"
                );
                let t = val(landing, "translation");
                println!("on-screen target: {target} · {t}");
                catalog.enforce(target, get(&c.jp, target), t)?;
            }
        }
        for (id, spec) in docs.contract.check(&k, text, jp) {
            println!("{id} · {} · {} · {}", spec.title, spec.action, spec.doc);
        }
        for id in docs.recommended(jp) {
            println!("decision: {id}");
        }
        return Ok(0);
    }
    if let Some(q) = option(&mut args, "--related")? {
        ensure!(!q.trim().is_empty() && args.is_empty(), "rules --related JAPANESE");
        let catalog = &p.documents()?.catalog;
        let corpus = p.all()?;
        let groups = catalog.query_groups(&q);
        let mut count = 0;
        for row in &corpus.text {
            let k = key(row);
            let jp = get(&corpus.jp, k);
            let cn = val(row, "translation");
            let related = if groups.is_empty() {
                jp.contains(&q)
            } else {
                !catalog.groups(jp).is_disjoint(&groups)
            };
            if !related {
                continue;
            }
            let hints = catalog
                .evaluate(k, jp, cn)
                .into_iter()
                .filter(|f| f.violation || q.contains(f.source) || !catalog.groups(f.source).is_disjoint(&groups))
                .map(|f| format!("{} {}", f.message(), f.doc))
                .collect::<Vec<_>>();
            println!("{k}\t{jp}\t{cn}\t{}", hints.join("；"));
            count += 1;
        }
        println!("related translations: {count}");
        return Ok(0);
    }
    if args
        .iter()
        .any(|s| matches!(s.as_str(), "--check" | "--strict" | "--staged" | "--diff"))
    {
        return gate::run(p, args);
    }
    ensure!(
        args.is_empty(),
        "rules [--check [--strict] [--staged] | --diff REV [--staged]]"
    );
    let docs = p.documents()?;
    let catalog = &docs.catalog;
    let corpus = p.all()?;
    docs.check_samples(&corpus.text)?;
    println!("{}", docs.scene_summary());
    catalog.audit(&corpus.jp)?;
    let mut choices = read(&p.group("choices", ""))?;
    let literals = read(&p.group("literals", ""))?;
    let mismatches = docs.contract.bindings.mismatches(&choices, &literals);
    ensure!(
        mismatches.is_empty(),
        "option and match-point translations mismatch: {mismatches:?}"
    );
    choices.extend(literals);
    choices.extend(read(&p.group("characters", ""))?);
    docs.audit(&corpus.text, &corpus.jp, &choices)?;
    let (examples, addresses) = reports(&docs, &corpus);
    print!("{examples}{addresses}");
    Ok(0)
}
