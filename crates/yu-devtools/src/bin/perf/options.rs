use super::*;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum FailOn {
    Never,
    Critical,
    Warn,
}

#[derive(Clone)]
pub(super) struct Options {
    pub(super) root: PathBuf,
    pub(super) out: PathBuf,
    pub(super) only: Vec<String>,
    pub(super) long: bool,
    pub(super) shots: bool,
    pub(super) vm_profile: bool,
    pub(super) aot_profile: bool,
    pub(super) native_profile: bool,
    pub(super) render_profile: bool,
    pub(super) graphics_profile: bool,
    pub(super) gpu: bool,
    pub(super) strict_transitions: bool,
    pub(super) true_names: bool,
    pub(super) pump_cap: Option<usize>,
    pub(super) unfused: bool,
    pub(super) clock: yu_vm::HostLocalTime,
    pub(super) baseline: Option<PathBuf>,
    pub(super) save_baseline: Option<PathBuf>,
    pub(super) fail_on: FailOn,
}

pub(super) fn replay_clock(input: &str) -> Option<yu_vm::HostLocalTime> {
    let mut fields = input.split(':');
    let hour = fields.next()?.parse().ok()?;
    let minute = fields.next()?.parse().ok()?;
    let second = fields.next()?.parse().ok()?;
    if fields.next().is_some() {
        return None;
    }
    yu_vm::HostLocalTime::new(2026, 11, 12, hour, minute, second, 0)
}

#[test]
pub(super) fn replay_clock_checks_time_fields() {
    assert_eq!(replay_clock("01:02:03").unwrap().minute, 2);
    for invalid in ["24:00:00", "12:60:00", "12:12:60", "12:00", "12:00:00:01"] {
        assert!(replay_clock(invalid).is_none());
    }
}

#[test]
pub(super) fn report_identifies_budget_and_backend_for_semantic_comparisons() {
    let defaults = build_report(&[], &parse_args(std::iter::empty()));
    assert_eq!(defaults.get("pump_cap"), Some(&Json::Null));
    assert_eq!(defaults.get("gpu"), Some(&Json::Bool(false)));
    let args = ["--gpu", "--pump-cap", "200000", "--unfused"]
        .into_iter()
        .map(String::from);
    let report = build_report(&[], &parse_args(args));
    assert_eq!(report.get("pump_cap").and_then(Json::as_u64), Some(200_000));
    assert_eq!(report.get("gpu"), Some(&Json::Bool(true)));
    assert_eq!(report.get("unfused"), Some(&Json::Bool(true)));
}

#[test]
pub(super) fn native_profile_reports_mode_and_rejects_command_tracing() {
    let report = build_report(&[], &parse_args(["--native-profile".to_string()].into_iter()));
    assert_eq!(report.get("native_profile"), Some(&Json::Bool(true)));
    for flag in ["--vm-profile", "--aot-profile"] {
        let args = [flag, "--native-profile"].into_iter().map(String::from);
        assert!(std::panic::catch_unwind(|| parse_args(args)).is_err());
    }
}

#[test]
pub(super) fn native_report_ranks_sites_and_checks_chain_totals() {
    let mut sample = yu_vm::vm::NativeProfile::default();
    sample.blocks.extend([((7, 8), 1), ((9, 4), 2)]);
    sample.edges.insert(((9, 4), (7, 8)), 1);
    sample.exits.insert(((7, 9), "planned"), 2);
    sample.lengths.extend([(1, 1), (2, 1)]);
    let mut result = ScenarioResult::new("example");
    result.aot.native_blocks = 3;
    result.aot.native_chains = 2;
    result.native_profiles.push(("warm-boot", sample));
    result.check_native_profiles();
    assert!(result.findings.is_empty());
    let json = scenario_json(&result);
    let step = &json.get("native_profiles").and_then(Json::as_array).unwrap()[0];
    assert_eq!(step.get("step").and_then(Json::as_str), Some("warm-boot"));
    let blocks = step.get("blocks").and_then(Json::as_array).unwrap();
    assert_eq!(blocks[0].get("script").and_then(Json::as_u64), Some(9));
    assert_eq!(blocks[0].get("hits").and_then(Json::as_u64), Some(2));
    result.native_profiles[0].1.edges.clear();
    result.check_native_profiles();
    assert!(result.findings.iter().any(|f| f.level == Level::Critical));
}

pub(super) fn parse_args(mut args: impl Iterator<Item = String>) -> Options {
    let mut opts = Options {
        root: PathBuf::from("game"),
        out: PathBuf::from("target/perf"),
        only: Vec::new(),
        long: false,
        shots: false,
        vm_profile: false,
        aot_profile: false,
        native_profile: false,
        render_profile: false,
        graphics_profile: false,
        gpu: false,
        strict_transitions: false,
        true_names: false,
        pump_cap: None,
        unfused: false,
        clock: replay_clock("12:34:20").unwrap(),
        baseline: None,
        save_baseline: None,
        fail_on: FailOn::Critical,
    };
    let mut positional = true;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--long" => opts.long = true,
            "--shots" => opts.shots = true,
            "--vm-profile" => opts.vm_profile = true,
            "--aot-profile" => opts.aot_profile = true,
            "--native-profile" => opts.native_profile = true,
            "--render-profile" => opts.render_profile = true,
            "--graphics-profile" => opts.graphics_profile = true,
            "--gpu" => opts.gpu = true,
            "--strict" => opts.strict_transitions = true,
            "--true-names" => opts.true_names = true,
            "--clock" => {
                opts.clock = args
                    .next()
                    .as_deref()
                    .and_then(replay_clock)
                    .expect("--clock requires HH:MM:SS");
            }
            "--unfused" => opts.unfused = true,
            "--pump-cap" => {
                opts.pump_cap = Some(
                    args.next()
                        .expect("--pump-cap requires a command count")
                        .parse()
                        .expect("--pump-cap requires an integer"),
                )
            }
            "--scenario" => {
                let value = args.next().expect("--scenario requires a name");
                opts.only
                    .extend(value.split(',').filter(|s| !s.is_empty()).map(str::to_string));
            }
            "--out" => opts.out = PathBuf::from(args.next().expect("--out requires a directory")),
            "--baseline" => opts.baseline = Some(PathBuf::from(args.next().expect("--baseline requires a file"))),
            "--save-baseline" => {
                opts.save_baseline = Some(PathBuf::from(args.next().expect("--save-baseline requires a file")))
            }
            "--fail-on" => {
                opts.fail_on = match args.next().expect("--fail-on requires a level").as_str() {
                    "never" => FailOn::Never,
                    "critical" => FailOn::Critical,
                    "warn" => FailOn::Warn,
                    other => panic!("--fail-on accepts only never|critical|warn, got {other}"),
                }
            }
            "--list" => {
                for scenario in scenario_defs() {
                    println!("{}", scenario.name);
                }
                std::process::exit(0);
            }
            "-h" | "--help" => {
                print_help();
                std::process::exit(0);
            }
            other if positional && !other.starts_with('-') => {
                opts.root = PathBuf::from(other);
                positional = false;
            }
            other => panic!("unknown argument {other} (--help for usage)"),
        }
    }
    assert!(
        !opts.native_profile || !(opts.vm_profile || opts.aot_profile),
        "--native-profile conflicts with --vm-profile and --aot-profile (command tracing disables native dispatch)"
    );
    opts
}

pub(super) fn print_help() {
    println!(
        "euphoria-perf <game-root> [--scenario a,b] [--long] [--shots] [--vm-profile|--aot-profile|--native-profile] [--render-profile] [--graphics-profile]\n\
         \x20             [--out dir] [--baseline file] [--save-baseline file] [--strict]\n\
         \x20             [--pump-cap n] [--clock HH:MM:SS] [--unfused]\n\
         \x20             [--fail-on never|critical|warn] [--list]"
    );
}
