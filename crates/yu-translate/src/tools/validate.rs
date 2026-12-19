mod check;
use anyhow::Result;
use anyhow::ensure;
pub use check::validate;
use serde_json::Value;
use serde_json::json;

use crate::tools::Project;
use crate::tools::flag;
use crate::tools::option;
use crate::tools::split;
use crate::tools::val;

pub struct Issue {
    pub severity: &'static str,
    pub key: String,
    pub rule: &'static str,
    pub detail: String,
}
impl Issue {
    pub fn new(severity: &'static str, k: &str, rule: &'static str, detail: impl Into<String>) -> Self {
        Self {
            severity,
            key: k.into(),
            rule,
            detail: detail.into(),
        }
    }
    pub fn line(&self) -> String {
        format!("{}\t{}\t{}\t{}\n", self.severity, self.key, self.rule, self.detail)
    }
}
pub struct Report {
    pub issues: Vec<Issue>,
    pub checked: usize,
    pub counts: Value,
    profile: Value,
}
fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}
fn first<'a>(v: &'a Value, fields: &[&str]) -> &'a str {
    fields.iter().map(|k| val(v, k)).find(|s| !s.is_empty()).unwrap_or("")
}
pub(super) fn profile(meta: &Value, args: &mut Vec<String>) -> Result<Value> {
    let mut profile = if meta["meta"]["text_pipeline"].is_object() {
        meta["meta"]["text_pipeline"].clone()
    } else {
        meta["text_pipeline"].clone()
    };
    if !profile.is_object() {
        profile = json!({});
    }
    let fallback = meta["meta"]["character_marks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r["mark"].as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    for (flag, name) in [("--mark", "marks"), ("--source-mark", "source_marks")] {
        let mut marks = vec![];
        while let Some(mark) = option(args, flag)? {
            if !mark.is_empty() {
                marks.push(mark);
            }
        }
        if marks.is_empty() {
            marks = strings(&profile[name]);
        }
        if marks.is_empty() {
            marks.clone_from(&fallback);
        }
        if marks.is_empty() && name == "source_marks" {
            marks = strings(&profile["marks"]);
        }
        profile[name] = json!(marks);
    }
    if !profile["ruby"].is_object() {
        profile["ruby"] = json!({});
    }
    for field in ["open", "mid", "close"] {
        if let Some(s) = option(args, &format!("--ruby-{field}"))? {
            profile["ruby"][field] = json!(s);
        }
    }
    let mut sep = first(&profile, &["two_part_separator", "two_part"]);
    if sep.is_empty() {
        sep = val(&profile["two_part"], "separator");
    }
    profile["two_part_separator"] = json!(option(args, "--two-part-separator")?.unwrap_or_else(|| sep.to_owned()));
    ensure!(args.is_empty(), "unknown argument {args:?}");
    Ok(profile)
}
fn spans<'a>(mut text: &'a str, open: &str, close: &str) -> Vec<&'a str> {
    let mut parts = vec![];
    while let Some((_, tail)) = text.split_once(open) {
        let Some((part, rest)) = tail.split_once(close) else {
            break;
        };
        parts.push(part);
        text = rest;
    }
    parts
}
pub fn run(p: &Project, mut args: Vec<String>) -> Result<i32> {
    let strict = flag(&mut args, "--strict");
    let corpus = p.all()?;
    let report = validate(p, &corpus, args)?;
    let hard = report.issues.iter().filter(|i| i.severity == "hard").count();
    let medium = report.issues.len() - hard;
    println!(
        "profile schema='{}' marks={} ruby_policy='{}'",
        val(&report.profile, "name_api"),
        report.profile["marks"],
        val(&report.profile, "ruby_policy")
    );
    println!("speaker lines checked={} hard={hard} medium={medium}", report.checked);
    for issue in report.issues.iter().take(30) {
        print!("{}", issue.line());
    }
    if report.issues.len() > 30 {
        println!("... {} more", report.issues.len() - 30);
    }
    let mut failed = hard > 0 || strict && medium > 0;
    if let Err(e) = split::check(p) {
        eprintln!("scene integrity: {e:#}");
        failed = true;
    }
    Ok(i32::from(failed))
}
