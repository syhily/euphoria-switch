use std::path::PathBuf;

use crate::perf::scenario::scenario_defs;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FailOn {
    Never,
    Critical,
    Warn,
}

#[derive(Clone)]
pub struct Options {
    pub root: PathBuf,
    pub out: PathBuf,
    pub only: Vec<String>,
    pub long: bool,
    pub shots: bool,
    pub vm_profile: bool,
    pub aot_profile: bool,
    pub native_profile: bool,
    pub render_profile: bool,
    pub graphics_profile: bool,
    pub gpu: bool,
    pub strict_transitions: bool,
    pub true_names: bool,
    pub pump_cap: Option<usize>,
    pub unfused: bool,
    pub clock: yu_model::clock::HostLocalTime,
    pub baseline: Option<PathBuf>,
    pub save_baseline: Option<PathBuf>,
    pub fail_on: FailOn,
}

pub fn replay_clock(input: &str) -> Option<yu_model::clock::HostLocalTime> {
    let mut fields = input.split(':');
    let hour = fields.next()?.parse().ok()?;
    let minute = fields.next()?.parse().ok()?;
    let second = fields.next()?.parse().ok()?;
    if fields.next().is_some() {
        return None;
    }
    yu_model::clock::HostLocalTime::new(2026, 11, 12, hour, minute, second, 0)
}

pub fn parse_args(mut args: impl Iterator<Item = String>) -> Options {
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
        clock: replay_clock("12:34:20").expect("default 12:34:20 clock literal is valid"),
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
