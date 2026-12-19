use std::path::PathBuf;

use yu_translate::pack_cli;
use yu_translate::review;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1).peekable();
    match args.peek().map(String::as_str) {
        Some("review") => {
            args.next();
            review::run(args)
        }
        Some("layout" | "validate" | "rules" | "sync-names" | "qa" | "split" | "merge" | "normalize" | "scan") => {
            let command = args.next().unwrap();
            match yu_translate::tools::run(&command, args) {
                Ok(0) => Ok(()),
                Ok(code) => std::process::exit(code),
                Err(error) => {
                    eprintln!("{command}: {error:#}");
                    std::process::exit(2)
                }
            }
        }
        Some("--help" | "-h") => {
            println!(
                "yu-translate [pack] [--input DIR] [--output FILE]\nyu-translate review [--full] [--base REV | --pr PR] [PATH...]\n{}",
                yu_translate::tools::HELP
            );
            Ok(())
        }
        _ => {
            if args.peek().is_some_and(|s| s == "pack") {
                args.next();
            }
            let root = std::env::current_dir()?
                .ancestors()
                .find(|p| p.join("switch/translate/metadata.json").exists())
                .map(PathBuf::from)
                .unwrap_or_default();
            pack_cli(args, root).map_err(anyhow::Error::msg)
        }
    }
}
