use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;

use anyhow::Result;
use serde_json::Value;
use serde_json::json;

use crate::review::Rows;
use crate::review::key;
use crate::review::serialize;
use crate::tools::Versions;
use crate::tools::changes;
use crate::tools::cut;
use crate::tools::scan::Counter;
use crate::tools::scan::Rule;
use crate::tools::scan::SIGNALS;
use crate::tools::scan::similarity;
use crate::tools::val;

#[derive(Default)]
pub struct Report {
    pub(super) rows: Rows,
    pub(super) jp: usize,
    pub(super) hu: usize,
    pub(super) signals: [usize; 5],
    pub(super) scenes: BTreeMap<(String, u32), usize>,
    pub(super) cats: Counter,
    pub(super) patterns: Counter,
}

impl Report {
    pub(super) fn collect(
        &mut self,
        docs: &crate::review::documents::Index,
        rules: &[Rule],
        origin: &str,
        sid: u32,
        v: Versions,
    ) {
        let addresses = docs.address_warnings(&v.text, &v.jp);
        for (r, j, m, h) in v.entries() {
            let hits: Vec<_> = docs
                .catalog
                .evaluate(key(r), j, m)
                .into_iter()
                .filter(|f| f.violation)
                .collect();
            let mechanical = docs.contract.check(key(r), m, j);
            let cases: Vec<_> = docs.recommended(j).collect();
            if !addresses.contains_key(key(r))
                && hits.is_empty()
                && mechanical.is_empty()
                && cases.is_empty()
                && (j.is_empty() || m.is_empty() || j == m)
            {
                continue;
            }
            self.jp += 1;
            self.hu += usize::from(!h.is_empty());
            let mut cats = vec![];
            let mut hints = Vec::<String>::new();
            if let Some(warning) = addresses.get(key(r)) {
                cats.push("address");
                hints.push(warning.clone());
            }
            if !cases.is_empty() {
                cats.push("decision");
                hints.extend(cases.into_iter().cloned());
            }
            if !mechanical.is_empty() {
                cats.push("contract");
                for spec in mechanical.values() {
                    hints.push(format!("{} · {}", spec.title, spec.doc));
                }
            }
            for f in &hits {
                let cat = if f.level.blocking() {
                    "term_required"
                } else {
                    "term_review"
                };
                if !cats.contains(&cat) {
                    cats.push(cat);
                }
                hints.push(format!("{} · {}", f.message(), f.doc));
            }
            for rule in rules.iter().filter(|rule| rule.matches(j)) {
                if !cats.contains(&rule.cat.as_str()) {
                    cats.push(rule.cat.as_str());
                }
                if !rule.hint.is_empty() && !hints.contains(&rule.hint) {
                    hints.push(rule.hint.clone());
                }
                self.patterns.add(&format!("{}\t{}", rule.cat, rule.pattern));
            }
            let d = similarity(j, m, h);
            let signal = if mechanical.values().any(|s| s.block) || hits.iter().any(|f| f.level.blocking()) {
                0
            } else if d.is_some_and(|n| n < 0.10) {
                1
            } else if cats.is_empty() {
                continue;
            } else if cats.iter().all(|&c| matches!(c, "tone" | "favor")) {
                3
            } else if d.is_some_and(|n| n >= 0.85) {
                4
            } else if d.is_some_and(|n| n < 0.30) {
                0
            } else {
                2
            };
            if cats.is_empty() {
                cats.push("diverge");
            }
            for cat in &cats {
                self.cats.add(cat);
            }
            self.signals[signal] += 1;
            *self.scenes.entry((origin.into(), sid)).or_default() += 1;
            let distance = d.map_or_else(|| json!(""), |n| json!(format!("{n:.3}").parse::<f64>().unwrap()));
            self.rows.push(json!({
                "key": key(r), "origin": origin, "signal": SIGNALS[signal], "cats": cats.join("+"),
                "d": distance, "hints": hints, "jp": j, "mt": m, "hu": h
            }));
        }
    }
    pub(super) fn summary(&self) -> String {
        let [hot, diverge, marker, rule, same] = self.signals;
        let mut out = format!(
            "# special_scan summary\n\n- scanned {} lines (valid candidate sources), {} with human reference\n- candidate {} lines: hot={hot} (fixed-rule conflict or marker+human divergence 0.10~0.30), diverge={diverge} (human divergence<0.10), marker={marker} (marker only), rule={rule} (decisions.md criteria met, review), same={same} (current translation≈human)\n\n## By category\n\n",
            self.jp,
            self.hu,
            self.rows.len()
        );
        for (c, (n, _)) in self.cats.ranked() {
            writeln!(out, "- {c}: {n}").unwrap();
        }
        out.push_str("\n## By marker (top 30)\n\n```\n");
        for (pat, (n, _)) in self.patterns.ranked().into_iter().take(30) {
            writeln!(
                out,
                "  {pat}\t{n}{}",
                if *n > 200 {
                    " <- suggest rule-level handling"
                } else {
                    ""
                }
            )
            .unwrap();
        }
        out.push_str("```\n");
        out
    }
    pub(super) fn output(mut self, dir: &Path, preview: bool) -> Result<()> {
        fn order(r: &Value) -> (Option<usize>, &str, &str) {
            (SIGNALS.iter().position(|s| r["signal"] == *s), val(r, "cats"), key(r))
        }
        self.rows.sort_by(|a, b| order(a).cmp(&order(b)));
        let mut table = String::from("signal\tcats\tkey\tdice\thint\tjp\tmt\thu\n");
        for (i, r) in self.rows.iter().enumerate() {
            let d = if r["d"].is_number() {
                r["d"].to_string()
            } else {
                String::new()
            };
            let hint = r["hints"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" | ");
            let (signal, cats, k) = (val(r, "signal"), val(r, "cats"), key(r));
            let [j, m, h] = ["jp", "mt", "hu"].map(|s| val(r, s));
            writeln!(
                table,
                "{signal}\t{cats}\t{k}\t{d}\t{hint}\t{}\t{}\t{}",
                cut(j, 48),
                cut(m, 48),
                cut(h, 48)
            )?;
            if preview && i < 40 {
                println!(
                    "[{signal}] {cats} {k} d={d}\n  JP: {}\n  MT: {}",
                    cut(j, 60),
                    cut(m, 60)
                );
                if !h.is_empty() {
                    println!("  HU: {}", cut(h, 60));
                }
            }
        }
        let mut scenes = String::from("origin\tsid\tcandidates\n");
        for ((origin, sid), n) in &self.scenes {
            writeln!(scenes, "{origin}\t{sid}\t{n}")?;
        }
        let summary = self.summary();
        changes(vec![
            (dir.join("candidates.jsonl"), serialize(&self.rows)),
            (dir.join("candidates.tsv"), table.into_bytes()),
            (dir.join("by_scene.tsv"), scenes.into_bytes()),
            (dir.join("summary.md"), summary.clone().into_bytes()),
        ])?;
        println!(
            "{}\n-> {}/summary.md",
            summary.lines().skip(2).take(2).collect::<Vec<_>>().join("\n"),
            dir.display()
        );
        Ok(())
    }
}
