use std::path::Path;

use yu_engine::export::{ExportFormat, ExportOptions};
use yu_engine::project::Project;

fn main() {
    let mut args = std::env::args_os();
    let program = args.next().unwrap_or_default();
    let Some(root) = args.next() else {
        eprintln!("usage: {} <game-dir> <output-dir>", program.to_string_lossy());
        std::process::exit(2);
    };
    let Some(out) = args.next() else {
        eprintln!("usage: {} <game-dir> <output-dir>", program.to_string_lossy());
        std::process::exit(2);
    };
    if args.next().is_some() {
        eprintln!("usage: {} <game-dir> <output-dir>", program.to_string_lossy());
        std::process::exit(2);
    }

    let result = Project::discover(Path::new(&root), None).and_then(|project| {
        let options = ExportOptions {
            format: ExportFormat::TranslateJson,
            script_key: Some([0x78, 0x1b, 0x73, 0x30]),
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
}
