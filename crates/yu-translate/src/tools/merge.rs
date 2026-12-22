use std::collections::BTreeMap;
use std::collections::HashMap;
use std::collections::HashSet;
use std::fmt::Write;
use std::fs;
use std::io;
use std::io::Read;

use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use anyhow::ensure;
use serde_json::json;

use crate::review::field;
use crate::review::key;
use crate::review::serialize;
use crate::tools::Project;
use crate::tools::Versions;
use crate::tools::changes;
use crate::tools::cut;
use crate::tools::dice;
use crate::tools::flag;
use crate::tools::ids;
use crate::tools::normalize;
use crate::tools::proof;
use crate::tools::qa;
use crate::tools::read;
use crate::tools::save;
use crate::tools::val;

pub(super) fn decision_ids(p: &Project) -> Result<Vec<u32>> {
    let dir = p.reports.join("merge/decisions");
    if dir.try_exists()? { ids(&dir) } else { Ok(vec![]) }
}
fn select(mut ids: Vec<u32>, args: &[String], optional: bool) -> Result<Vec<u32>> {
    let (lo, hi) = match args {
        [] if optional => return Ok(ids),
        [sid] => {
            let n = sid.parse::<u32>()?;
            (n, n)
        }
        [lo, hi] => (lo.parse()?, hi.parse()?),
        _ => bail!("specify a scene ID or inclusive SID END range"),
    };
    ensure!(lo <= hi, "reversed scene range");
    ids.retain(|s| (lo..=hi).contains(s));
    ensure!(!ids.is_empty(), "no files found for {lo}..{hi}");
    Ok(ids)
}
fn progress(p: &Project) -> Result<BTreeMap<u32, String>> {
    let path = p.reports.join("merge/progress.tsv");
    let mut rows = BTreeMap::new();
    if path.try_exists()? {
        for line in fs::read_to_string(path)?.lines().filter(|l| !l.is_empty()) {
            let (sid, _) = line.split_once('\t').context("progress.tsv missing tab")?;
            rows.insert(sid.parse()?, line.to_owned());
        }
    }
    Ok(rows)
}
fn record(p: &Project, sid: u32, verdict: &str, note: &str) -> Result<()> {
    ensure!(
        matches!(verdict, "mt" | "hu" | "mix") && !note.contains(['\t', '\n', '\r']),
        "progress SID mt|hu|mix [single-line note]"
    );
    let ids = p.ids()?;
    ensure!(ids.contains(&sid), "unknown scene s{sid}");
    let mut rows = progress(p)?;
    let path = p.decisions(sid);
    let n = if path.try_exists()? { read(&path)?.len() } else { 0 };
    rows.insert(sid, format!("{sid}\t{verdict}\t{n}\t{note}"));
    let data = rows.values().map(|s| format!("{s}\n")).collect::<String>();
    save(&p.reports.join("merge/progress.tsv"), &data)?;
    println!("s{sid}: {verdict} decisions={n} | done {}/{}", rows.len(), ids.len());
    Ok(())
}
fn export(sid: u32, v: &Versions) -> String {
    let mut out = format!("######## scene s{sid} ({} keys) ########\n", v.text.len());
    for (r, j, m, h) in v.entries() {
        let _ = writeln!(out, "--- {} line={} ---\nJP: {j}", key(r), r["line"]);
        if h == m {
            let _ = writeln!(out, "MT=HU: {m}");
        } else {
            let _ = writeln!(
                out,
                "MT: {m}\nHU: {}",
                if h == j { "(untranslated, same as Japanese)" } else { h }
            );
        }
    }
    out
}
fn body(s: &str, mark: char) -> String {
    let text = if cut(s, 8).contains(mark) && !(mark == '：' && s.starts_with('“')) {
        s.split_once(mark).map_or(s, |(_, r)| r)
    } else {
        s
    };
    text.replace(['“', '”', '「', '」'], "")
}
fn dump(sid: u32, v: &Versions) {
    println!("===== s{sid} ({} lines) =====", v.text.len());
    for (r, j, m, h) in v.entries() {
        let mut d = String::new();
        let mut mark = "";
        if !j.is_empty() && h != j && m.chars().count() > 6 && h.chars().count() > 6 {
            d = format!("{:.2}", dice(&body(m, '：'), &body(h, '「')));
            if d.as_str() < "0.15" {
                mark = " <<<";
            }
        }
        println!("[{}|pc{}|{d}] {}\n  JP: {j}\n  MT: {m}", r["line"], r["pc"], key(r));
        if !h.is_empty() {
            println!("  HU: {h}{mark}");
        }
    }
}
pub fn decide(p: &Project, sid: u32, data: &str) -> Result<()> {
    let docs = p.documents()?;
    let catalog = &docs.catalog;
    let jp = field(read(&p.scene(sid, ".jp"))?, "japanese");
    let rows = read(&p.scene(sid, ""))?;
    let keys: HashSet<_> = rows.iter().map(key).collect();
    let mut seen = HashSet::new();
    let mut decisions = vec![];
    for (idx, line) in data.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let n = idx + 1;
        let (k, text) = line.split_once('\t').with_context(|| format!("L{n}: missing tab"))?;
        let k = k.trim();
        ensure!(keys.contains(k) && jp.contains_key(k), "L{n}: s{sid} missing {k}");
        ensure!(seen.insert(k), "L{n}: duplicate {k}");
        let fixed = normalize::decision(text).with_context(|| format!("L{n}: {k}"))?;
        docs.contract.enforce(k, &jp[k], &fixed)?;
        catalog.enforce(k, &jp[k], &fixed)?;
        decisions.push(json!({"key":k,"text":fixed}));
    }
    ensure!(!decisions.is_empty(), "input is empty; keeping existing decisions");
    changes(vec![(p.decisions(sid), serialize(&decisions))])?;
    println!("s{sid}: wrote {} decisions", decisions.len());
    Ok(())
}
fn apply(p: &Project, sids: &[u32], check: bool) -> Result<i32> {
    let docs = p.documents()?;
    let catalog = &docs.catalog;
    let mut corpus = p.all()?;
    let mut pending = vec![];
    let mut decisions = vec![];
    let mut changed = 0;
    let mut indexes: HashMap<_, _> = corpus.text.iter_mut().map(|r| (key(r).to_owned(), r)).collect();
    let mut seen = HashSet::new();
    for &sid in sids {
        let path = p.scene(sid, "");
        let mut rows = read(&path)?;
        let start = changed;
        let mut by_key: HashMap<_, _> = rows.iter_mut().map(|r| (key(r).to_owned(), r)).collect();
        for mut d in read(&p.decisions(sid))? {
            let k = key(&d);
            ensure!(seen.insert(k.to_owned()), "duplicate decision {k}");
            let row = by_key.get_mut(k).with_context(|| format!("s{sid} does not have {k}"))?;
            ensure!(corpus.jp.contains_key(k), "{k} missing Japanese source");
            let fixed = normalize::decision(val(&d, "text")).with_context(|| k.to_owned())?;
            docs.contract.enforce(k, &corpus.jp[k], &fixed)?;
            catalog.enforce(k, &corpus.jp[k], &fixed)?;
            if row["translation"] != fixed {
                row["translation"] = json!(fixed);
                indexes.get_mut(k).context("scene changed")?["translation"] = json!(fixed);
                changed += 1;
            }
            d["text"] = json!(fixed);
            decisions.push(d);
        }
        if start != changed {
            pending.push((path, serialize(&rows)));
        }
    }
    for link in docs.mismatches(&corpus.text) {
        ensure!(
            !link.keys.iter().any(|k| seen.contains(k)),
            "{} · {} must match exactly: {}",
            link.doc,
            link.title,
            link.keys.join("、")
        );
    }
    let warnings = qa::warnings(&corpus, &decisions);
    if !check {
        changes(pending)?;
    }
    println!(
        "scenes={} decisions={} {}={changed} noop={} dup_warn={}",
        sids.len(),
        decisions.len(),
        if check { "pending" } else { "applied" },
        decisions.len() - changed,
        warnings.len()
    );
    for w in warnings.iter().take(40) {
        print!("  DUP: {w}");
    }
    Ok(i32::from(check && changed > 0))
}
pub fn run(p: &Project, mut args: Vec<String>) -> Result<i32> {
    ensure!(!args.is_empty(), "specify a merge subcommand; see merge --help");
    let mode = args.remove(0);
    match mode.as_str() {
        "decide" if args.len() == 1 => {
            let sid = args[0].parse()?;
            let mut data = String::new();
            io::stdin().read_to_string(&mut data)?;
            decide(p, sid, &data)?;
        }
        "progress" if args.len() >= 2 => record(p, args[0].parse()?, &args[1], &args[2..].join(" "))?,
        "apply" => {
            let check = flag(&mut args, "--check");
            return apply(p, &select(decision_ids(p)?, &args, true)?, check);
        }
        "proof" => {
            let (kind, range) = args.split_first().context("proof negation|direction [SID [END]]")?;
            proof::run(p, kind, select(p.ids()?, range, true)?)?;
        }
        "dump" | "export" | "scan" => {
            let ids = if mode == "export" && args == ["--todo"] {
                let done = progress(p)?;
                p.ids()?.into_iter().filter(|id| !done.contains_key(id)).collect()
            } else {
                select(p.ids()?, &args, false)?
            };
            let catalog = (mode == "scan").then(|| p.catalog()).transpose()?;
            let dir = p.reports.join("merge/review");
            for &sid in &ids {
                let v = Versions::load(|s| p.scene(sid, s))?;
                match mode.as_str() {
                    "dump" => dump(sid, &v),
                    "scan" => {
                        if let Some(cat) = catalog.as_ref() {
                            proof::scan(sid, &v, cat);
                        }
                    }
                    _ => save(&dir.join(format!("s{sid}.txt")), &export(sid, &v))?,
                }
            }
            if mode == "export" {
                println!("exported {} scenes -> {}", ids.len(), dir.display());
            }
        }
        _ => bail!("invalid merge argument; see merge --help"),
    }
    Ok(0)
}
