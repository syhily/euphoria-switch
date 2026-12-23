use std::collections::BTreeMap;
use std::collections::HashSet;

use anyhow::Context;
use anyhow::Result;
use anyhow::ensure;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;

use crate::review::proposals;

pub type Rows = Vec<Value>;
pub type Choices = BTreeMap<String, BTreeMap<String, Choice>>;
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Base {
    Old,
    New,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(untagged)]
pub enum Choice {
    Pick(Base),
    Edit { kind: Custom, base: Base, text: String },
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Custom {
    Custom,
}

pub fn parse_rows(bytes: &[u8], path: &str) -> Result<Rows> {
    let mut keys = HashSet::new();
    let mut rows = vec![];
    for (i, line) in std::str::from_utf8(bytes)?
        .trim_start_matches('\u{feff}')
        .lines()
        .enumerate()
    {
        if line.trim().is_empty() {
            continue;
        }
        let row: Value = serde_json::from_str(line).with_context(|| format!("{path}:{} invalid JSON", i + 1))?;
        let k = row["key"]
            .as_str()
            .with_context(|| format!("{path}:{} missing key", i + 1))?;
        ensure!(keys.insert(k.to_owned()), "{path}: duplicate key {k}");
        rows.push(row);
    }
    Ok(rows)
}
pub fn key(row: &Value) -> &str {
    row["key"].as_str().expect("validated JSONL key")
}
pub fn translation(row: &Value) -> Option<&str> {
    row["translation"].as_str()
}
pub fn field(rows: Rows, name: &str) -> BTreeMap<String, String> {
    rows.into_iter()
        .filter_map(|row| Some((key(&row).to_owned(), row[name].as_str()?.to_owned())))
        .collect()
}

pub struct Scene {
    pub offers: Option<BTreeMap<String, proposals::Offer>>,
    pub id: String,
    pub path: String,
    pub original: Option<Vec<u8>>,
    pub digest: Option<String>,
    pub base: Rows,
    pub work: Rows,
    pub head: Rows,
    pub remote: Option<Rows>,
    pub jp: BTreeMap<String, String>,
    pub h: usize,
    pub pairs: BTreeMap<String, (Option<usize>, Option<usize>)>,
}
impl Scene {
    pub fn index(&mut self) {
        for (i, row) in self.base.iter().enumerate() {
            self.pairs.entry(key(row).into()).or_default().0 = Some(i);
        }
        for (i, row) in self.work.iter().enumerate() {
            self.pairs.entry(key(row).into()).or_default().1 = Some(i);
        }
    }
    pub fn pair(&self, k: &str) -> Result<(Option<&Value>, Option<&Value>)> {
        let (a, b) = self.pairs.get(k).with_context(|| format!("unknown entry {k}"))?;
        if let Some(offers) = &self.offers {
            let local = b.map(|i| &self.work[i]);
            return Ok((local, offers.get(k).map(|o| &o.row).or(local)));
        }
        Ok((a.map(|i| &self.base[i]), b.map(|i| &self.work[i])))
    }
    pub fn resolve(&self, k: &str, choice: &Choice) -> Result<Option<Value>> {
        let (a, b) = self.pair(k)?;
        if let Some(offers) = &self.offers {
            ensure!(a.is_some(), "{k} missing local manuscript");
            if matches!(choice, Choice::Pick(Base::New)) {
                ensure!(
                    offers.get(k).is_some_and(|o| !o.blocked),
                    "{k} source or structure changed; manual handling required"
                );
            }
        }
        let base = match choice {
            Choice::Pick(base) | Choice::Edit { base, .. } => base,
        };
        let row = match base {
            Base::Old => a,
            Base::New => b,
        };
        match choice {
            Choice::Pick(_) => Ok(row.cloned()),
            Choice::Edit { text, .. } => {
                let mut r = row.or(b).or(a).context("missing translation")?.clone();
                r["translation"] = json!(text);
                Ok(Some(r))
            }
        }
    }
    pub fn merged(&self, choices: &BTreeMap<String, Choice>, commit: bool) -> Result<Rows> {
        self.merged_from(if commit { &self.head } else { &self.work }, choices)
    }
    pub(crate) fn merged_remote(&self, choices: &BTreeMap<String, Choice>) -> Result<Rows> {
        let remote = self.remote.as_ref().context("PR source snapshot required")?;
        self.merged_from(remote, choices)
    }
    fn merged_from(&self, src: &Rows, choices: &BTreeMap<String, Choice>) -> Result<Rows> {
        let mut rows: BTreeMap<_, _> = src.iter().map(|r| (key(r), r.clone())).collect();
        for (k, c) in choices {
            if let Some(mut row) = self.resolve(k, c)? {
                if self.offers.is_some() {
                    let mut target = rows
                        .get(k.as_str())
                        .context("target does not exist; PR cannot add entries")?
                        .clone();
                    target["translation"] = row["translation"].take();
                    row = target;
                }
                rows.insert(k, row);
            } else {
                rows.remove(k.as_str());
            }
        }
        let mut order: Vec<_> = src.iter().map(key).collect();
        let mut seen: HashSet<_> = order.iter().copied().collect();
        for list in [&self.base, &self.work] {
            let mut anchor = order.len();
            for k in list.iter().rev().map(key).filter(|k| rows.contains_key(*k)) {
                if seen.insert(k) {
                    order.insert(anchor, k);
                } else {
                    anchor = order.iter().position(|s| *s == k).unwrap_or(anchor);
                }
            }
        }
        Ok(order.into_iter().filter_map(|k| rows.remove(k)).collect())
    }
}

pub fn diff(a: Option<&str>, b: Option<&str>) -> Value {
    let (Some(a), Some(b)) = (a, b) else {
        return Value::Null;
    };
    if a == b {
        return Value::Null;
    }
    let a: Vec<_> = a.chars().collect();
    let b: Vec<_> = b.chars().collect();
    let mut pending = vec![(0, a.len(), 0, b.len())];
    let mut blocks = vec![];
    while let Some((lo, hi, l, r)) = pending.pop() {
        let mut best = (lo, l, 0);
        let mut lengths = vec![0; r - l + 1];
        for (i, c) in a.iter().enumerate().take(hi).skip(lo) {
            let mut prev = 0;
            for j in l..r {
                let n = if *c == b[j] { prev + 1 } else { 0 };
                prev = std::mem::replace(&mut lengths[j - l + 1], n);
                if n > best.2 {
                    best = (i + 1 - n, j + 1 - n, n);
                }
            }
        }
        let (i, j, n) = best;
        if n == 0 {
            continue;
        }
        blocks.push(best);
        if lo < i && l < j {
            pending.push((lo, i, l, j));
        }
        if i + n < hi && j + n < r {
            pending.push((i + n, hi, j + n, r));
        }
    }
    blocks.sort_unstable();
    blocks.push((a.len(), b.len(), 0));
    let (mut x, mut y) = (0, 0);
    let mut ops = vec![];
    for (i, j, len) in blocks {
        if x < i || y < j {
            let op = if x == i {
                "insert"
            } else if y == j {
                "delete"
            } else {
                "replace"
            };
            ops.push(json!([op, x, i, y, j]));
        }
        if len > 0 {
            ops.push(json!(["equal", i, i + len, j, j + len]));
        }
        x = i + len;
        y = j + len;
    }
    Value::Array(ops)
}
