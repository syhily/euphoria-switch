use std::path::PathBuf;
use std::process::ExitCode;

use yu_translate::cli;
use yu_translate::pack_cli;
use yu_translate::review;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(2)),
        Err(error) => {
            eprintln!("{error:#}");
            ExitCode::from(2)
        }
    }
}

fn run(args: &[String]) -> Result<i32, anyhow::Error> {
    let Some(first) = args.first() else {
        println!("{}", cli::top_help());
        return Ok(0);
    };
    if matches!(first.as_str(), "--help" | "-h" | "help") {
        if let Some(sub) = args.get(1)
            && let Some(help) = cli::command_help(sub)
        {
            println!("{help}");
        } else {
            println!("{}", cli::top_help());
        }
        return Ok(0);
    }
    if first == "review" {
        review::run(args[1..].iter().cloned())?;
        return Ok(0);
    }
    if cli::is_tools_command(first) {
        return yu_translate::tools::run(first, args[1..].iter().cloned());
    }
    let pack_args: Vec<String> = if first == "pack" {
        args[1..].to_vec()
    } else {
        args.to_vec()
    };
    pack_cli(pack_args.into_iter(), project_root()).map_err(anyhow::Error::msg)?;
    Ok(0)
}

fn project_root() -> PathBuf {
    std::env::current_dir()
        .ok()
        .and_then(|cwd| {
            cwd.ancestors()
                .find(|p| p.join("localization/translate/metadata.json").exists())
                .map(PathBuf::from)
        })
        .unwrap_or_default()
}
