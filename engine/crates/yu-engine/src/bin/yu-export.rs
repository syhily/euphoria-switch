use std::path::Path;

use yu_engine::export::{ExportFormat, ExportOptions, TextCodecChoice};
use yu_engine::project::Project;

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
        "usage: {} <game-dir> <output-dir> [--text-codec auto|cp932|gbk|big5|cp949|cp1252|utf8]",
        program.to_string_lossy()
    );
    let Some(root) = argv.next() else {
        return Err(usage);
    };
    let Some(out) = argv.next() else {
        return Err(usage);
    };
    let mut text_codec = TextCodecChoice::Auto;
    while let Some(flag) = argv.next() {
        match flag.to_string_lossy().as_ref() {
            "--text-codec" => {
                let Some(value) = argv.next() else {
                    return Err("--text-codec requires a value".into());
                };
                text_codec = TextCodecChoice::parse(&value.to_string_lossy())?;
            }
            other => return Err(format!("unknown argument `{other}`\n{usage}")),
        }
    }

    let result = Project::discover(Path::new(&root), None).and_then(|project| {
        let options = ExportOptions {
            format: ExportFormat::TranslateJson,
            script_key: Some([0x78, 0x1b, 0x73, 0x30]),
            text_codec,
            ..ExportOptions::default()
        };
        yu_engine::export::export_project(&project, Path::new(&out), &options)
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
