mod action;
mod baseline;
mod checks;
mod console;
mod exec;
mod options;
mod plan;
mod report;
mod result;
mod sample;
mod scenario;
mod stats;
mod timed_action;

use std::collections::BTreeMap;
use std::fmt::Write as _;

use baseline::compare_baseline;
use baseline::load_baseline;
use console::print_findings;
use console::print_hotspots;
use console::print_summary;
use exec::run_scenario;
pub use options::FailOn;
pub use options::Options;
pub use options::parse_args;
pub use options::replay_clock;
pub use report::build_report;
pub use report::json_num;
pub use report::scenario_json;
pub use report::step_json;
pub use result::Level;
pub use result::ScenarioResult;
use scenario::long_scenario;
use scenario::scenario_defs;
pub use stats::StepStats;

pub fn run_perf(args: impl Iterator<Item = String>) {
    if std::env::var_os("EUPHORIA_PERF_LOG").is_some() {
        install_logger();
    }
    let opts = parse_args(args);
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
