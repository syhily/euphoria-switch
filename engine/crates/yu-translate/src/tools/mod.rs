use crate::review::{field, key, parse_rows, serialize, write, Rows};
use anyhow::{bail, ensure, Context, Result};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

mod gate;
mod layout;
mod merge;
mod names;
mod normalize;
pub(crate) use normalize::spacing_needed;
mod proof;
mod qa;
mod scan;
mod split;
#[cfg(test)]
mod tests;
mod validate;

pub const HELP: &str = "yu-translate validate    数据完整性、名签、标点注册和 ruby
yu-translate rules       术语规则与关联译文
yu-translate sync-names  同步 v2 角色名签与识别记号
yu-translate layout      完整段落排版与字体检查
yu-translate qa          质量报告、同句异译、决策一致性
yu-translate split       拆分 text*.jsonl 或检查场景
yu-translate merge       导出、对照、决策、应用与进度
yu-translate normalize   规范标点和中西文间距
yu-translate scan        特殊表达及多版本分歧
使用 yu-translate <命令> --help 查看参数";

struct Project {
    root: PathBuf,
    input: PathBuf,
    reports: PathBuf,
}
impl Project {
    fn catalog(&self) -> Result<crate::terms::Catalog> {
        Ok(self.documents()?.catalog)
    }
    fn documents(&self) -> Result<crate::review::documents::Index> {
        let mut docs = crate::review::documents::Index::load(&self.root)?;
        docs.contract.load_bindings(&self.input)?;
        Ok(docs)
    }
    fn scene(&self, sid: u32, suffix: &str) -> PathBuf {
        self.input.join(format!("scenes/s{sid}{suffix}.jsonl"))
    }
    fn group(&self, name: &str, suffix: &str) -> PathBuf {
        self.input.join(name).join(format!("{name}{suffix}.jsonl"))
    }
    fn decisions(&self, sid: u32) -> PathBuf {
        self.reports.join(format!("merge/decisions/s{sid}.jsonl"))
    }
    fn ids(&self) -> Result<Vec<u32>> {
        ids(&self.input.join("scenes"))
    }
    fn all(&self) -> Result<Corpus> {
        let mut text = Vec::new();
        let mut jp = BTreeMap::new();
        let mut seen = HashSet::new();
        let ids = self.ids()?;
        ensure!(!ids.is_empty(), "未找到场景文件");
        for &sid in &ids {
            let entries = read(&self.scene(sid, ""))?;
            for row in &entries {
                ensure!(
                    seen.insert(key(row).to_owned()),
                    "s{sid} 跨场景重复 key {}",
                    key(row)
                );
            }
            text.extend(entries);
            for (k, j) in field(read(&self.scene(sid, ".jp"))?, "japanese") {
                ensure!(jp.insert(k.clone(), j).is_none(), "日文 key 重复 {k}");
            }
        }
        Ok(Corpus { text, jp, ids })
    }
}
struct Corpus {
    text: Rows,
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
        let aux = path("")
            .file_stem()
            .is_some_and(|s| s == "choices" || s == "literals");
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
fn dice(a: &str, b: &str) -> f64 {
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
fn read(path: &Path) -> Result<Rows> {
    let rows = parse_rows(
        &fs::read(path).with_context(|| path.display().to_string())?,
        &path.display().to_string(),
    )?;
    ensure!(
        rows.iter().all(|r| !key(r).trim().is_empty()),
        "{}: 空 key",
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
fn save(path: &Path, data: &str) -> Result<()> {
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
        "{name} 需要参数"
    );
    args.remove(i);
    Ok(Some(args.remove(i)))
}
fn changes(files: Vec<(PathBuf, Vec<u8>)>) -> Result<()> {
    let mut pending = Vec::new();
    for (path, bytes) in files {
        ensure!(!path.is_symlink(), "拒绝写入符号链接 {}", path.display());
        let old = if path.exists() {
            Some(fs::read(&path)?)
        } else {
            None
        };
        if old.as_ref() != Some(&bytes) {
            pending.push((path, old, bytes));
        }
    }
    for (i, (path, _, bytes)) in pending.iter().enumerate() {
        if let Err(err) = write(path, Some(bytes)) {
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
            "validate" => "[--strict] [--mark M]... [--source-mark M]...\n    [--ruby-open S] [--ruby-mid S] [--ruby-close S] [--two-part-separator S]",
            "sync-names" => "[--check | --apply] [--export FILE | --registrations FILE]  先校验外部名签，再按 characters.jsonl 同步",
            "rules" => "[--check [--strict] [--staged] | --diff REV [--staged] | --related 日文 | --explain KEY]\n    --staged 读取 Git 暂存区并与 HEAD 比较；--strict 阻断违规和未经确认的规则弱化",
            "layout"=>"--check [--output DIR] [--font NAME] [--size PX --width PX --height PX --leading PX]",
            "qa" => "[--strict] [--output DIR]",
            "split" => "[--check | --apply]  默认只检查，--apply 才写入 scenes/",
            "normalize" => "[--check | --apply] [--spacing-only | --punctuation-only]  默认只检查",
            "scan" => "[SID ...] [--output DIR]  多个 SID 为离散场景",
            "merge" => "<子命令>\n  dump SID [END]                        三稿对照\n  export SID [END] | export --todo      导出对照文本\n  scan SID [END]                        人名、数字及符号检查\n  proof negation|direction [SID [END]]  否定、使役与被动检查\n  decide SID < decisions.tsv            替换该场决策\n  apply [SID [END]] [--check]           应用决策，--check 仅预览\n  progress SID mt|hu|mix [备注]         记录审校进度",
            _ => bail!("未知命令 {cmd}"),
        };
        println!("yu-translate {cmd} {usage}\n通用参数：--input DIR 译文目录；--reports DIR 报告根目录（默认 target/review）");
        return Ok(0);
    }
    let here = std::env::current_dir()?;
    let root = here
        .ancestors()
        .find(|p| p.join("switch/assets/translate").is_dir())
        .unwrap_or(&here);
    let project = Project {
        root: root.into(),
        input: option(&mut args, "--input")?
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join("switch/assets/translate")),
        reports: option(&mut args, "--reports")?
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join("target/review")),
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
        _ => bail!("未知命令 {cmd}"),
    }
}
