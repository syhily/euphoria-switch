mod catalog;
use std::collections::BTreeMap;
use std::collections::BTreeSet;

use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use anyhow::ensure;
pub use catalog::Catalog;
use regex::Regex;
use serde_json::Value;
use serde_json::json;

mod markdown;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Hard,
    Required,
    Review,
    Reference,
}
impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Self::Hard => "hard",
            Self::Required => "required",
            Self::Review => "review",
            Self::Reference => "reference",
        }
    }
    pub fn blocking(self) -> bool {
        matches!(self, Self::Hard | Self::Required)
    }
}
#[derive(Debug)]
pub(crate) struct Rule {
    source: String,
    expected: String,
    level: Level,
    doc: String,
    scope: Scope,
    reason: String,
    identity: String,
}
#[derive(Debug, Default, PartialEq, Eq, serde::Serialize)]
enum Scope {
    #[default]
    All,
    Pc(u32, u32, u32),
    Scene(u32, u32),
    Speaker(String),
    Route(String),
    Stage(String),
    Adult(bool),
    Source(String),
}
#[derive(Clone, Debug)]
pub struct Finding<'a> {
    pub level: Level,
    pub source: &'a str,
    pub expected: &'a str,
    pub doc: &'a str,
    pub reason: &'a str,
    pub violation: bool,
    pub verdict: &'static str,
    identity: &'a str,
}
impl<'a> Finding<'a> {
    pub fn id(&self) -> &'a str {
        self.identity
    }
    pub fn message(&self) -> String {
        let kind = match self.level {
            Level::Hard => "禁用",
            Level::Required => "固定",
            Level::Review => "复核",
            Level::Reference => "参考",
        };
        if self.expected.starts_with('→') {
            format!("跨条译出：{} {}", self.source, self.expected)
        } else if self.expected == "-" {
            format!("{}：{}", self.verdict, self.source)
        } else {
            format!("{kind}：{} → {}", self.source, self.expected)
        }
    }
}
impl Rule {
    fn finding(&self, verdict: &'static str) -> Finding<'_> {
        Finding {
            level: self.level,
            source: &self.source,
            expected: &self.expected,
            doc: &self.doc,
            reason: &self.reason,
            violation: matches!(verdict, "禁用" | "违反" | "待复核"),
            verdict,
            identity: &self.identity,
        }
    }
    fn new(source: &str, expected: &str, level: Level, doc: &str, scope: Scope, reason: &str) -> Self {
        let identity = format!(
            "term-{}",
            &crate::review::hash(
                &serde_json::to_vec(&(
                    doc.split(':').next(),
                    &scope,
                    source,
                    level == Level::Hard,
                    (level == Level::Reference && scope == Scope::All).then_some(expected)
                ))
                .unwrap()
            )[..24]
        );
        Self {
            source: source.to_owned(),
            expected: expected.to_owned(),
            level,
            doc: doc.to_owned(),
            scope,
            reason: reason.to_owned(),
            identity,
        }
    }
}
impl Scope {
    fn priority(&self) -> u8 {
        match self {
            Self::Pc(..) => 0,
            Self::Scene(..) => 1,
            Self::Source(_) => 2,
            Self::Speaker(_) => 3,
            _ => 4,
        }
    }
}
