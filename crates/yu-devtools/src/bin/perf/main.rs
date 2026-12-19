use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::path::PathBuf;
use std::time::Instant;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use yu_engine::engine::Engine;
use yu_engine::engine::FrameOpSummary;
use yu_engine::engine::FrameReport;
use yu_format::json::Value as Json;
use yu_host::create_engine_at;
use yu_render::core::RenderPhases;

mod action;
mod actions;
mod compare_audits;
mod console;
mod evaluate_audits;
mod evaluate_step;
mod json;
mod options;
mod result;
mod run;
mod sample;
mod scenario_defs;
mod step;

use action::*;
use actions::*;
use compare_audits::*;
use console::*;
use evaluate_audits::*;
use evaluate_step::*;
use json::*;
use options::*;
use result::*;
use run::*;
use sample::*;
use scenario_defs::*;
use step::*;

fn main() {
    if std::env::var_os("EUPHORIA_PERF_LOG").is_some() {
        install_logger();
    }
    let opts = parse_args(std::env::args().skip(1));
    let mut defs = scenario_defs();
    if opts.long {
        defs.push(long_scenario());
    }
    if !opts.only.is_empty() {
        defs.retain(|def| opts.only.iter().any(|name| name == def.name));
        if defs.is_empty() {
            panic!("no matching scenario; --list shows the available names");
        }
    }
    std::fs::create_dir_all(&opts.out).expect("failed to create the output directory");

    let mut results = Vec::new();
    for def in &defs {
        let result = run_scenario(&opts.root, def, &opts);
        results.push(result);
    }

    if opts.aot_profile {
        let mut hits = BTreeMap::new();
        for result in &results {
            for profile in &result.profiles {
                for (_, id, pc, n) in &profile.sites {
                    *hits.entry((*id, *pc)).or_insert(0u64) += *n;
                }
            }
        }
        let mut data = String::new();
        let minimum = std::env::var("YU_AOT_PROFILE_MIN")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(2000);
        for ((id, pc), count) in hits {
            if count < minimum {
                continue;
            }
            writeln!(data, "{id}\t{pc}\t{count}").unwrap();
        }
        std::fs::write(opts.out.join("aot.tsv"), data).expect("write AOT site counts");
    }
    let report = build_report(&results, &opts);
    let report_path = opts.out.join("report.json");
    std::fs::write(&report_path, yu_format::json::to_pretty(&report)).expect("failed to write report.json");
    println!("\nreport: {}", report_path.display());

    if let Some(path) = &opts.save_baseline {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(path, yu_format::json::to_pretty(&report)).expect("failed to write the baseline");
        println!("baseline written to {}", path.display());
    }
    if let Some(path) = &opts.baseline {
        let baseline = load_baseline(path);
        let regressions = compare_baseline(&mut results, &baseline);
        println!("baseline comparison: {regressions} regressions >25%");

        let report = build_report(&results, &opts);
        std::fs::write(&report_path, yu_format::json::to_pretty(&report)).expect("failed to write report.json");
    }

    print_hotspots(&results);
    print_summary(&results);
    let (info, warn, critical) = print_findings(&results);
    println!("\nfindings: {info} info, {warn} warn, {critical} critical");

    let exit = match opts.fail_on {
        FailOn::Never => false,
        FailOn::Critical => critical > 0,
        FailOn::Warn => critical > 0 || warn > 0,
    };
    if exit {
        std::process::exit(1);
    }
}

struct StderrLogger;

impl log::Log for StderrLogger {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }

    fn log(&self, record: &log::Record) {
        eprintln!("[{}] {}", record.level(), record.args());
    }

    fn flush(&self) {}
}

static LOGGER: StderrLogger = StderrLogger;

fn install_logger() {
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(log::LevelFilter::Warn);
}
