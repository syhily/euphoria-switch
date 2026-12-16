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
  --full           review full manuscript (including unchanged scenes)
  --with-choices   review choices, branch match points, and name-tag registrations
  --base REV       comparison base, default HEAD
  --pr NUMBER      compare current manuscript with GitHub PR by key using local contracts
  --target MODE    sync (PR default: update main branch and PR), local (adopt locally only), source (push source branch only), feedback (GitHub review feedback)
  --output PATH    output HTML, default target/review/git-review/index.html
  --generate-only  generate offline HTML only
  --host HOST      local listen address, default 127.0.0.1
  --port PORT      listen port, auto-assigned by default
  --no-browser     do not open the browser automatically
Paths are relative to the repository root; default switch/assets/translate/scenes";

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
    progress::begin("starting");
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
        git::text(&cwd, &["rev-parse", "--show-toplevel"])
            .context("run inside the project repository")?,
    );
    let mut opt = Options::new(project);
    let mut pr = None;
    let mut aux = false;
    let mut target = None;
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .with_context(|| format!("{arg} requires a parameter"))
        };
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
                    _ => bail!("--target supports only sync / local / source / feedback"),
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
            s if s.starts_with('-') => bail!("unknown argument {s}\n{HELP}"),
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
    ensure!(target.is_none() || pr.is_some(), "--target requires --pr");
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
            "PR supports only manuscripts, choices, and match points"
        );
        ensure!(opt.base == "HEAD", "--pr cannot be combined with --base");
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
    getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("random generation failed: {e}"))?;
    Ok(bytes.iter().map(|v| format!("{v:02x}")).collect())
}
fn now() -> Result<String> {
    Ok(time::OffsetDateTime::now_utc().format(&time::format_description::well_known::Rfc3339)?)
}

#[cfg(test)]
mod tests;
