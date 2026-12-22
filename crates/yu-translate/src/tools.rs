use anyhow::Context;
use anyhow::Result;
use anyhow::bail;

use crate::cli;

mod project;
pub use project::Corpus;
pub use project::Project;
pub(crate) use project::Versions;
pub use project::changes;
pub use project::dice;
pub use project::read;
pub use project::replace;
pub use project::save;

pub mod gate;
mod layout;
pub mod merge;
pub mod names;
pub mod normalize;
pub(crate) use normalize::spacing_needed;

mod proof;
pub mod qa;
pub mod quotes;
pub mod routes;
pub mod scan;
pub mod split;
pub mod validate;

pub(crate) use project::cut;
pub(crate) use project::get;
pub(crate) use project::ids;
pub(crate) use project::val;

pub(crate) fn flag(args: &mut Vec<String>, name: &str) -> bool {
    cli::take_flag(args, name)
}

pub(crate) fn option(args: &mut Vec<String>, name: &str) -> Result<Option<String>> {
    cli::take_option(args, name)
}

pub fn run(cmd: &str, args: impl Iterator<Item = String>) -> Result<i32> {
    let mut args: Vec<String> = args.collect();
    if cli::has_help_flag(&args) {
        let help = cli::command_help(cmd).with_context(|| format!("unknown command {cmd}"))?;
        println!("{help}");
        return Ok(0);
    }
    let cli::ProjectOptions { root, input, reports } = cli::extract_project_options(&mut args)?;
    let project = Project {
        root,
        checks_fallback: None,
        input,
        reports,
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
        "routes" => routes::run(&project, args),
        "quotes" => quotes::run(&project, args),
        _ => bail!("unknown command {cmd}"),
    }
}
