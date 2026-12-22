mod bundle;
mod contract;
mod corpus;
pub mod documents;
pub mod git;
pub(crate) use git::export_translation;
pub(crate) use git::text as git_text;

pub mod layout;
pub mod model;
mod progress;
pub mod proposals;
use proposals::Target;

pub mod quality;
mod render;
pub mod server;
pub mod storage;
pub mod workflow;

use std::path::PathBuf;

use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use anyhow::ensure;
pub use model::Rows;
pub use model::field;
pub use model::key;
pub use model::parse_rows;
pub(crate) use quality::issues;
use sha2::Digest;
use sha2::Sha256;
pub use storage::serialize;
pub use storage::write;

pub const SCENES: &str = "localization/translate/scenes";
pub const AUX: [&str; 2] = [
    "localization/translate/choices/choices.jsonl",
    "localization/translate/literals/literals.jsonl",
];
const HELP: &str = "yu-translate review [OPTIONS] [PATH ...]
  --full           review full manuscript (including unchanged scenes)
  --route NAME     open review on a route line (all route-line scenes preloaded for switching; list with `yu-translate routes`)
  --base REV       comparison base, default HEAD
  --pr NUMBER      compare current manuscript with GitHub PR by key using local contracts
  --target MODE    sync (PR default: update main branch and PR), local (adopt locally only), source (push source branch only), feedback (GitHub review feedback)
  --output PATH    output HTML, default target/review/git-review/index.html
  --generate-only  generate offline HTML only
  --host HOST      local listen address, default 127.0.0.1
  --port PORT      listen port, auto-assigned by default
  --no-browser     do not open the browser automatically
Paths are relative to the repository root; default localization/translate/scenes";

#[derive(Clone)]
pub struct Options {
    project: PathBuf,
    root: PathBuf,
    pub base: String,
    pub paths: Vec<String>,
    pub extra_paths: Vec<String>,
    full: bool,
    pub output: PathBuf,
    host: String,
    port: u16,
    offline: bool,
    browser: bool,
    pub pr: Option<git::PullRequest>,
    pub target: Target,
    pub partial_contracts: Option<String>,
    pub route: Option<String>,
}
impl Options {
    pub fn new(project: PathBuf) -> Self {
        Self {
            root: project.clone(),
            project,
            base: "HEAD".into(),
            paths: vec![],
            extra_paths: vec![],
            full: false,
            output: "target/review/git-review/index.html".into(),
            host: "127.0.0.1".into(),
            port: 0,
            offline: false,
            browser: true,
            pr: None,

            target: Target::Local,

            partial_contracts: None,
            route: None,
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
    let project =
        PathBuf::from(git::text(&cwd, &["rev-parse", "--show-toplevel"]).context("run inside the project repository")?);
    let mut opt = Options::new(project);
    let mut pr = None;
    let mut target = None;
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} requires a parameter"));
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
            "--route" => opt.route = Some(value()?),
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
    expand_route_paths(&mut opt)?;
    if opt.paths.is_empty() {
        opt.paths.push(SCENES.into());
    }
    for file in AUX {
        if !opt.paths.iter().any(|p| p == file) {
            opt.paths.push(file.into());
        }
    }
    opt.output = opt.project.join(&opt.output);
    ensure!(target.is_none() || pr.is_some(), "--target requires --pr");
    opt.target = target.unwrap_or_else(|| if pr.is_some() { Target::Sync } else { Target::Local });
    if let Some(number) = pr {
        ensure!(
            opt.paths.iter().all(|p| p == SCENES || proposals::manuscript(p)),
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

pub(crate) fn route_sids(docs: &documents::Index) -> std::collections::BTreeSet<u32> {
    docs.routes_order
        .iter()
        .flat_map(|line| line.nodes.iter().map(|n| n.sid))
        .collect()
}

pub(crate) fn ensure_route_paths(opt: &mut Options, docs: &documents::Index, route_name: Option<&str>) -> Result<()> {
    let sids = route_sids(docs);
    if let Some(name) = route_name {
        docs.route_line(name)
            .with_context(|| format!("unknown route line {name:?}; list with `yu-translate routes`"))?;
    }
    let mut extra = opt.extra_paths.clone();
    for file in AUX {
        extra.push(file.into());
    }
    for sid in sids {
        extra.push(format!("{SCENES}/s{sid}.jsonl"));
    }
    extra.sort();
    extra.dedup();
    opt.extra_paths = extra;
    Ok(())
}

pub(crate) fn expand_route_paths(opt: &mut Options) -> Result<()> {
    let Some(route_name) = opt.route.clone() else {
        return Ok(());
    };
    let docs = if opt.partial_contracts.is_some() {
        documents::Index::load_partial(&opt.project, opt.partial_contracts.as_deref().unwrap_or_default())?
    } else {
        documents::Index::load(&opt.project)?
    };
    ensure_route_paths(opt, &docs, Some(&route_name))?;
    opt.full = true;
    Ok(())
}
