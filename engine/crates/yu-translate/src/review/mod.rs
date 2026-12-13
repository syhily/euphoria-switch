//! Local translation review from repository snapshots.
mod contract;
mod corpus;
pub(crate) mod documents;
mod git;
pub(crate) use git::{export_translation, text as git_text};
pub(crate) mod layout;
mod model;
mod progress;
mod proposals;
use proposals::Target;
mod quality;
mod render;
mod server;
mod storage;
mod workflow;

pub(crate) use model::{field, key, parse_rows, Rows};
pub(crate) use quality::issues;
pub(crate) use storage::{serialize, write};

use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::PathBuf;

const SCENES: &str = "switch/assets/translate/scenes";
const AUX: [&str; 2] = [
    "switch/assets/translate/choices/choices.jsonl",
    "switch/assets/translate/literals/literals.jsonl",
];
const HELP: &str = "yu-translate review [OPTIONS] [PATH ...]
  --full           全稿校阅（包含未变更场景）
  --with-choices   联审选项、分支匹配点和名签注册点
  --base REV       对比基准，默认 HEAD
  --pr NUMBER      按 key 对照当前主稿与 GitHub PR，使用本地契约
  --target MODE    sync（PR 默认，同时更新主分支与 PR）、local（仅本地采用）、source（仅推送来源分支）、feedback（GitHub 审校意见）
  --output PATH    输出 HTML，默认 target/review/git-review/index.html
  --generate-only  仅生成离线 HTML
  --host HOST      本机监听地址，默认 127.0.0.1
  --port PORT      监听端口，默认自动分配
  --no-browser     不自动打开浏览器
路径相对于仓库根目录，默认 switch/assets/translate/scenes";

#[derive(Clone)]
struct Options {
    project: PathBuf,
    root: PathBuf,
    base: String,
    paths: Vec<String>,
    full: bool,
    output: PathBuf,
    host: String,
    port: u16,
    offline: bool,
    browser: bool,
    pr: Option<git::PullRequest>,
    target: Target,
}
impl Options {
    fn new(project: PathBuf) -> Self {
        Self {
            root: project.clone(),
            project,
            base: "HEAD".into(),
            paths: vec![],
            full: false,
            output: "target/review/git-review/index.html".into(),
            host: "127.0.0.1".into(),
            port: 0,
            offline: false,
            browser: true,
            pr: None,
            target: Target::Local,
        }
    }
}

pub fn run(args: impl Iterator<Item = String>) -> Result<()> {
    progress::begin("启动");
    match start(args) {
        Err(error) => {
            progress::newline();
            Err(error)
        }
        run => run,
    }
}

fn start(args: impl Iterator<Item = String>) -> Result<()> {
    let mut args = args.peekable();
    if args.peek().is_some_and(|s| s == "--help" || s == "-h") {
        println!("{HELP}");
        return Ok(());
    }
    let cwd = std::env::current_dir()?;
    let project = PathBuf::from(
        git::text(&cwd, &["rev-parse", "--show-toplevel"]).context("请在项目仓库内运行")?,
    );
    let mut opt = Options::new(project);
    let mut pr = None;
    let mut aux = false;
    let mut target = None;
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} 需要参数"));
        match arg.as_str() {
            "--base" => opt.base = value()?,
            "--output" => opt.output = value()?.into(),
            "--host" => opt.host = value()?,
            "--port" => opt.port = value()?.parse()?,
            "--pr" => pr = Some(value()?),
            "--target" => {
                target = Some(match value()?.as_str() {
                    "sync" => Target::Sync,
                    "local" => Target::Local,
                    "source" => Target::Source,
                    "feedback" => Target::Feedback,
                    _ => bail!("--target 仅支持 sync / local / source / feedback"),
                })
            }
            "--no-browser" => opt.browser = false,
            "--generate-only" => opt.offline = true,
            "--full" => opt.full = true,
            "--with-choices" => aux = true,
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(());
            }
            "--" => {
                opt.paths.extend(args);
                break;
            }
            s if s.starts_with('-') => bail!("未知参数 {s}\n{HELP}"),
            _ => opt.paths.push(arg),
        }
    }
    if opt.paths.is_empty() {
        opt.paths.push(SCENES.into());
    }
    if aux || opt.paths.iter().any(|p| AUX.contains(&p.as_str())) {
        for file in AUX {
            if !opt.paths.iter().any(|p| p == file) {
                opt.paths.push(file.into());
            }
        }
    }
    opt.output = opt.project.join(&opt.output);
    ensure!(target.is_none() || pr.is_some(), "--target 需要 --pr");
    opt.target = target.unwrap_or(if pr.is_some() {
        Target::Sync
    } else {
        Target::Local
    });
    if let Some(number) = pr {
        ensure!(
            opt.paths
                .iter()
                .all(|p| p == SCENES || proposals::manuscript(p)),
            "PR 仅支持正文、选项和匹配点"
        );
        ensure!(opt.base == "HEAD", "--pr 不能与 --base 同时使用");
        git::open_pr(&mut opt, &number)?;
    }
    let review = workflow::Review::build(opt, None)?;
    if !review.opt.offline {
        server::serve(review)?;
    }
    Ok(())
}
pub(crate) fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn token() -> Result<String> {
    let mut bytes = [0; 18];
    getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("随机数生成失败: {e}"))?;
    Ok(bytes.iter().map(|v| format!("{v:02x}")).collect())
}
fn now() -> Result<String> {
    Ok(time::OffsetDateTime::now_utc().format(&time::format_description::well_known::Rfc3339)?)
}

#[cfg(test)]
mod tests;
