use std::collections::BTreeMap;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use anyhow::Context;
use anyhow::Result;
use anyhow::ensure;
use serde_json::Value;

use crate::review::Rows;
use crate::review::field;
use crate::review::key;
use crate::review::parse_rows;
use crate::review::write;

pub struct Project {
    pub root: PathBuf,
    pub input: PathBuf,
    pub reports: PathBuf,
    pub checks_fallback: Option<String>,
}
impl Project {
    pub(crate) fn catalog(&self) -> Result<crate::terms::Catalog> {
        Ok(self.documents()?.catalog)
    }
    pub(crate) fn documents(&self) -> Result<crate::review::documents::Index> {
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
    pub(crate) fn ids(&self) -> Result<Vec<u32>> {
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
    pub(crate) jp: BTreeMap<String, String>,
    pub(crate) ids: Vec<u32>,
}

pub(crate) struct Versions {
    pub(crate) text: Rows,
    pub(crate) jp: BTreeMap<String, String>,
    pub(crate) human: BTreeMap<String, String>,
}
impl Versions {
    pub(crate) fn load(path: impl Fn(&str) -> PathBuf) -> Result<Self> {
        let aux = path("").file_stem().is_some_and(|s| s == "choices" || s == "literals");
        Ok(Self {
            text: read(&path(""))?,
            jp: field(read(&path(".jp"))?, if aux { "text" } else { "japanese" }),
            human: field(read(&path(".human"))?, if aux { "text" } else { "human" }),
        })
    }
    pub(crate) fn entries(&self) -> impl Iterator<Item = (&Value, &str, &str, &str)> {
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
pub(crate) fn ids(dir: &Path) -> Result<Vec<u32>> {
    crate::scene_files(dir)
        .map_err(anyhow::Error::msg)?
        .iter()
        .map(|p| -> Result<u32> {
            let stem = p
                .file_stem()
                .and_then(|s| s.to_str())
                .context("non-UTF8 scenario filename")?;
            let num = stem.get(1..).context("scenario filename too short")?;
            Ok(num.parse()?)
        })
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
pub(crate) fn val<'a>(row: &'a Value, field: &str) -> &'a str {
    row[field].as_str().unwrap_or("")
}
pub(crate) fn get<'a>(map: &'a BTreeMap<String, String>, k: &str) -> &'a str {
    map.get(k).map_or("", String::as_str)
}
pub(crate) fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
pub fn save(path: &Path, data: &str) -> Result<()> {
    write(path, Some(data.as_bytes()))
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
