use std::path::PathBuf;

use yu_engine::project::Project;
use yu_engine::unpack::{parse_name_codec, unpack_project, UnpackOptions};

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(2);
    }
}

fn run() -> Result<(), String> {
    let mut argv = std::env::args_os();
    let program = argv.next().unwrap_or_default();
    let usage = format!(
        "usage: {} <project-root> [out-dir] [--path VIRTUAL] [--data PATH] [--name-codec cp932|gbk|big5|cp949|cp1252|utf8] [--list] [--force]",
        program.to_string_lossy()
    );
    let mut positionals: Vec<PathBuf> = Vec::new();
    let mut data_override: Option<PathBuf> = None;
    let mut path = String::new();
    let mut name_codec_raw: Option<String> = None;
    let mut list_flag = false;
    let mut force = false;

    while let Some(arg) = argv.next() {
        let token = arg.to_string_lossy();
        match token.as_ref() {
            "--data" => {
                let Some(value) = argv.next() else {
                    return Err("--data requires a value".into());
                };
                data_override = Some(PathBuf::from(value));
            }
            "--path" => {
                let Some(value) = argv.next() else {
                    return Err("--path requires a value".into());
                };
                path = value.to_string_lossy().into_owned();
            }
            "--name-codec" => {
                let Some(value) = argv.next() else {
                    return Err("--name-codec requires a value".into());
                };
                name_codec_raw = Some(value.to_string_lossy().into_owned());
            }
            "--list" => {
                list_flag = true;
            }
            "--force" => {
                force = true;
            }
            "--help" | "-h" => {
                println!("{usage}");
                return Ok(());
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown argument `{other}`\n{usage}"))
            }
            _ => positionals.push(PathBuf::from(arg)),
        }
    }

    if positionals.is_empty() || positionals.len() > 2 {
        return Err(usage);
    }
    let root = &positionals[0];
    let list_only = list_flag || positionals.len() < 2;
    let out_dir = if list_only {
        None
    } else {
        positionals.get(1).cloned()
    };
    let name_codec = parse_name_codec(name_codec_raw.as_deref()).map_err(|error| error.message)?;

    let project = match Project::discover(root, data_override.as_deref()) {
        Ok(project) => project,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(error.exit);
        }
    };
    let options = UnpackOptions {
        path,
        out_dir: out_dir.clone(),
        name_codec,
        force,
    };
    let report = match unpack_project(&project, &options) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(error.exit);
        }
    };

    if let Some(out) = out_dir.as_deref() {
        println!(
            "unpack: files={} dirs={} bytes={} skipped={} failed={}",
            report.files, report.dirs, report.bytes, report.skipped, report.failed
        );
        println!("-> {}", out.display());
        println!("manifest: {}", out.join("unpack-manifest.jsonl").display());
        println!("summary: {}", out.join("unpack-summary.json").display());
    } else {
        println!(
            "unpack --list: files={} dirs={}",
            report.listed, report.dirs
        );
    }
    for error in report.errors.iter().take(20) {
        println!("[error] {error}");
    }
    if report.errors.len() > 20 {
        println!("[error] ... {} more", report.errors.len() - 20);
    }
    if report.failed > 0 {
        return Err(format!(
            "unpack had {} failures; see manifest",
            report.failed
        ));
    }
    Ok(())
}
