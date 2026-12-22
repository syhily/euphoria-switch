#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::path::PathBuf;

use yu_devtools::export::ExportFormat;
use yu_devtools::export::ExportOptions;
use yu_devtools::export::TextCodecChoice;
use yu_devtools::export::TextProfile;
use yu_engine::project::Project;

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(2);
    }
}

fn parse_script_key(value: &str) -> Result<Option<[u8; 4]>, String> {
    let trimmed = value.trim();
    if trimmed.eq_ignore_ascii_case("auto") {
        return Ok(None);
    }
    let hex = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    if hex.len() != 8 {
        return Err(format!("--script-key requires 8 hex digits or `auto`, got `{value}`"));
    }
    let mut key = [0u8; 4];
    for (slot, chunk) in key.iter_mut().zip(hex.as_bytes().chunks_exact(2)) {
        let part = std::str::from_utf8(chunk).map_err(|_| format!("invalid hex in --script-key `{value}`"))?;
        *slot = u8::from_str_radix(part, 16).map_err(|_| format!("invalid hex in --script-key `{value}`"))?;
    }
    Ok(Some(key))
}

fn load_profile(path: &str) -> Result<TextProfile, String> {
    let bytes = std::fs::read(path).map_err(|error| format!("failed to read text profile {path}: {error}"))?;
    let text = std::str::from_utf8(&bytes).map_err(|error| format!("text profile {path} is not UTF-8: {error}"))?;
    let value =
        yu_format::json::parse(text).map_err(|error| format!("text profile {path} JSON parse failed: {error}"))?;
    TextProfile::from_json(&value).map_err(|error| error.message)
}

fn run() -> Result<(), String> {
    let mut argv = std::env::args_os();
    let program = argv.next().unwrap_or_default();
    let usage = format!(
        "usage: {} <game-dir> <output-dir> [--text-codec auto|cp932|gbk|big5|cp949|cp1252|utf8] [--format csv|translate-json] [--data PATH] [--script-key HEX|auto] [--no-literals] [--text-profile PATH]",
        program.to_string_lossy()
    );
    let mut positionals: Vec<PathBuf> = Vec::new();
    let mut text_codec = TextCodecChoice::Auto;
    let mut format = ExportFormat::TranslateJson;
    let mut data_override: Option<PathBuf> = None;
    let mut script_key: Option<[u8; 4]> = Some([0x78, 0x1b, 0x73, 0x30]);
    let mut include_literals = true;
    let mut text_profile: Option<TextProfile> = None;

    while let Some(arg) = argv.next() {
        let token = arg.to_string_lossy();
        match token.as_ref() {
            "--text-codec" => {
                let Some(value) = argv.next() else {
                    return Err("--text-codec requires a value".into());
                };
                text_codec = TextCodecChoice::parse(&value.to_string_lossy())?;
            }
            "--format" => {
                let Some(value) = argv.next() else {
                    return Err("--format requires a value".into());
                };
                format = ExportFormat::parse(&value.to_string_lossy())?;
            }
            "--data" => {
                let Some(value) = argv.next() else {
                    return Err("--data requires a value".into());
                };
                data_override = Some(PathBuf::from(value));
            }
            "--script-key" => {
                let Some(value) = argv.next() else {
                    return Err("--script-key requires a value".into());
                };
                script_key = parse_script_key(&value.to_string_lossy())?;
            }
            "--no-literals" => {
                include_literals = false;
            }
            "--text-profile" => {
                let Some(value) = argv.next() else {
                    return Err("--text-profile requires a value".into());
                };
                text_profile = Some(load_profile(&value.to_string_lossy())?);
            }
            "--help" | "-h" => {
                println!("{usage}");
                return Ok(());
            }
            other if other.starts_with('-') => return Err(format!("unknown argument `{other}`\n{usage}")),
            _ => positionals.push(PathBuf::from(arg)),
        }
    }

    if positionals.len() != 2 {
        return Err(usage);
    }
    let root = &positionals[0];
    let out = &positionals[1];

    let result = Project::discover(Path::new(root), data_override.as_deref()).and_then(|project| {
        let options = ExportOptions {
            format,
            script_key,
            text_codec,
            include_literals,
            text_profile,
            ..ExportOptions::default()
        };
        yu_devtools::export::export_project(&project, Path::new(out), &options)
    });

    match result {
        Ok(report) => {
            println!(
                "exported scripts={} text={} literals={} characters={} choices={} skipped={}",
                report.scripts,
                report.text_units + report.scenario_units,
                report.literal_units,
                report.characters,
                report.choices,
                report.skipped.len()
            );
            for warning in report.warnings {
                eprintln!("warning: {warning}");
            }
        }
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(error.exit);
        }
    }
    Ok(())
}
