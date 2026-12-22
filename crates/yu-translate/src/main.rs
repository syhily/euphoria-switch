use std::process::ExitCode;

use yu_translate::cli;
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
    anyhow::bail!("unknown command `{first}`; run `yu-translate --help` for available commands");
}
