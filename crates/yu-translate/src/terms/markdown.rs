mod catalog;

use std::collections::BTreeMap;

use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use anyhow::ensure;
use regex::Regex;

use crate::terms::Level;
use crate::terms::Level::Hard;
use crate::terms::Level::Reference;
use crate::terms::Level::Required;
use crate::terms::Level::Review;
use crate::terms::Rule;
use crate::terms::Scope;

fn range(s: &str) -> Result<(u32, u32)> {
    let (a, b) = s.split_once(['-', '–']).unwrap_or((s, s));
    let (a, b) = (a.parse()?, b.trim_start_matches("pc").trim_start_matches('s').parse()?);
    ensure!(a <= b, "reversed range {s}");
    Ok((a, b))
}
impl Scope {
    fn parse(s: &str) -> Result<Self> {
        Ok(match s {
            "全部" => Self::All,
            "H" => Self::Adult(true),
            "普通" => Self::Adult(false),
            _ if s.starts_with('s') => {
                if let Some((sid, pc)) = s[1..].split_once(":pc") {
                    let (a, b) = range(pc)?;
                    Self::Pc(sid.parse()?, a, b)
                } else {
                    let (a, b) = range(&s[1..])?;
                    Self::Scene(a, b)
                }
            }
            _ => {
                let (kind, v) = s.split_once('：').context("missing scope type")?;
                ensure!(!v.is_empty(), "scope is empty");
                match kind {
                    "路线" => Self::Route(v.into()),
                    "阶段" => Self::Stage(v.into()),
                    "角色" => Self::Speaker(v.into()),
                    "原文" => Self::Source(v.into()),
                    _ => bail!("unknown scope {s}"),
                }
            }
        })
    }
    fn overlaps(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Pc(s, a, b), Self::Pc(t, c, d)) => s == t && a <= d && b >= c,
            (Self::Scene(a, b), Self::Scene(c, d)) => a <= d && b >= c,
            _ => self == other,
        }
    }
}
fn level(s: &str) -> Result<Level> {
    match s {
        "禁用" => Ok(Hard),
        "固定" => Ok(Required),
        "复核" => Ok(Review),
        "参考" => Ok(Reference),
        _ => bail!("unknown level {s}"),
    }
}
fn matcher(map: &BTreeMap<String, Vec<Rule>>) -> Result<Option<Regex>> {
    let mut words: Vec<_> = map.keys().collect();
    if words.is_empty() {
        return Ok(None);
    }
    words.sort_by_key(|s| std::cmp::Reverse(s.len()));
    Ok(Some(Regex::new(
        &words
            .into_iter()
            .map(|s| regex::escape(s))
            .collect::<Vec<_>>()
            .join("|"),
    )?))
}
