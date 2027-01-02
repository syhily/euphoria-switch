#![allow(clippy::unwrap_used)]

mod compare;
mod metrics;
mod report;
mod residency;
mod scenarios;
mod stats;
mod tier;

use std::fs;
use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use euphoria_macos::app::build_game_engine;
use euphoria_macos::app::install_builtin_cursors;
use euphoria_macos::paths::GAME_TITLE;
use euphoria_macos::paths::HostDirs;
use euphoria_macos::paths::LaunchOptions;
use euphoria_macos::paths::is_game_data_dir;
use euphoria_macos::present::MetalPresenter;
use euphoria_macos::window::MacWindow;
use yu_engine::engine::Engine;
use yu_render::wgpu::DeviceOptions;
use yu_render::wgpu::GpuContext;

use crate::metrics::error_log;
use crate::report::RunInfo;
use crate::report::Thresholds;
use crate::scenarios::Options;
use crate::scenarios::SCENARIOS;
use crate::scenarios::Soak;
use crate::tier::Tier;

const USAGE: &str = "macos-soak — long-running resource stability test on the native Metal host

USAGE:
  macos-soak --data <dir> [--save <dir>] [--tier smoke|soak|overnight] [options]

OPTIONS:
  --tier <name>                  smoke (~10 min), soak (~2 h) or overnight (~8 h); default smoke
  --duration <secs>              scale the tier so its budget matches this wall-clock time
  --out <dir>                    output directory for soak.csv, report.md and verdict.txt
  --scenarios <list>             comma-separated subset of dialogue,skip,config,saveload,backlog,cgmode,movie,title,mixed,lifecycle
  --sample-every <secs>          sampling interval; default 1
  --fast                         run engine ticks without 60 fps pacing
  --no-present                   skip presenting to the window surface
  --validate                     enable the Metal validation layer (MTL_DEBUG_LAYER=1)
  --horizon-budgets              run every scenario under the Horizon GPU budget table (the asset
                                 cache keeps its host cap) to validate it on Metal
  --max-gpu-growth <MiB/min>     steady-state GPU growth limit; default 1.0
  --max-footprint-growth <MiB>   steady-state growth limit of footprint minus the asset cache; default 1.0
  --recycle-ratio <ratio>        return-to-title recycling limit; default 1.10
  --latency-ratio <ratio>        second-half latency growth limit; default 1.20
  --asset-cache-mb <MiB>         override the texture store budget (default: the host's 384 MiB)
  --prefetch-mb <MiB>            override the prefetch pool budget (default: the host's 192 MiB)
  --cpu-pixel-budget-mb <MiB>    pin the frozen cpu pixel budget instead of deriving it from the hot set
  --cpu-pixel-warm-ticks <N>     keep frozen cpu pixels for N ticks after their last read (default 1)
  --baseline <dir>               a previous soak output directory; compares per-scenario steady-state
                                 memory and p95 latency against it (compare.md) and fails on regressions
  --compare-ratio <ratio>        baseline comparison limit; default 1.15
  --warmup <secs>                seconds skipped before slope fitting; default 60
  --stall <secs>                 single-frame watchdog; default 120
  --help";

struct Cli {
    data_dir: Option<PathBuf>,
    save_dir: Option<PathBuf>,
    out_dir: PathBuf,
    tier: Tier,
    total: Duration,
    scaled: bool,
    sample_every: Duration,
    fast: bool,
    present: bool,
    validate: bool,
    horizon_budgets: bool,
    asset_cache_mb: Option<usize>,
    prefetch_mb: Option<usize>,
    cpu_pixel_budget_mb: Option<usize>,
    cpu_pixel_warm_ticks: Option<u64>,
    stall: Duration,
    only: Vec<String>,
    thresholds: Thresholds,
    baseline: Option<PathBuf>,
}

fn main() {
    let cli = match parse_args() {
        Ok(cli) => cli,
        Err(error) => {
            eprintln!("macos-soak: {error}");
            std::process::exit(2);
        }
    };
    match run(cli) {
        Ok(passed) => std::process::exit(if passed { 0 } else { 1 }),
        Err(error) => {
            eprintln!("macos-soak: {error}");
            std::process::exit(1);
        }
    }
}

fn parse_args() -> Result<Cli, String> {
    let tier = Tier::parse("smoke").ok_or("internal: smoke tier missing")?;
    let mut cli = Cli {
        data_dir: None,
        save_dir: None,
        out_dir: PathBuf::from("target/macos-soak"),
        total: tier.budget(),
        tier,
        scaled: false,
        sample_every: Duration::from_secs(1),
        fast: false,
        present: true,
        validate: false,
        horizon_budgets: false,
        asset_cache_mb: None,
        prefetch_mb: None,
        cpu_pixel_budget_mb: None,
        cpu_pixel_warm_ticks: None,
        stall: Duration::from_secs(120),
        only: Vec::new(),
        thresholds: Thresholds::default(),
        baseline: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut next = |flag: &str| args.next().ok_or_else(|| format!("{flag} requires a value"));
        match arg.as_str() {
            "--help" | "-h" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            "--data" => cli.data_dir = Some(PathBuf::from(next("--data")?)),
            "--save" => cli.save_dir = Some(PathBuf::from(next("--save")?)),
            "--out" => cli.out_dir = PathBuf::from(next("--out")?),
            "--tier" => {
                let name = next("--tier")?;
                let tier =
                    Tier::parse(&name).ok_or_else(|| format!("unknown tier `{name}` (smoke, soak, overnight)"))?;
                cli.total = tier.budget();
                cli.tier = tier;
                cli.scaled = false;
            }
            "--duration" => {
                let value = next("--duration")?;
                let secs: f64 = value.parse().map_err(|_| format!("invalid --duration `{value}`"))?;
                if secs < 30.0 {
                    return Err(format!("--duration must be at least 30 seconds (got {value})"));
                }
                let duration = Duration::from_secs_f64(secs);
                cli.tier = cli
                    .tier
                    .scaled(duration.as_secs_f64() / cli.tier.budget().as_secs_f64());
                cli.total = duration;
                cli.scaled = true;
            }
            "--scenarios" => {
                let list = next("--scenarios")?;
                for name in list.split(',').map(str::trim).filter(|name| !name.is_empty()) {
                    if !SCENARIOS.contains(&name) {
                        return Err(format!(
                            "unknown scenario `{name}` (choose from {})",
                            SCENARIOS.join(", ")
                        ));
                    }
                    cli.only.push(name.to_string());
                }
            }
            "--sample-every" => {
                let value = next("--sample-every")?;
                let secs: f64 = value.parse().map_err(|_| format!("invalid --sample-every `{value}`"))?;
                cli.sample_every = Duration::from_secs_f64(secs.max(0.1));
            }
            "--fast" => cli.fast = true,
            "--no-present" => cli.present = false,
            "--validate" => cli.validate = true,
            "--horizon-budgets" => cli.horizon_budgets = true,
            "--asset-cache-mb" => {
                let value = next("--asset-cache-mb")?;
                cli.asset_cache_mb = Some(
                    value
                        .parse()
                        .map_err(|_| format!("invalid --asset-cache-mb `{value}`"))?,
                );
            }
            "--prefetch-mb" => {
                let value = next("--prefetch-mb")?;
                cli.prefetch_mb = Some(value.parse().map_err(|_| format!("invalid --prefetch-mb `{value}`"))?);
            }
            "--cpu-pixel-budget-mb" => {
                let value = next("--cpu-pixel-budget-mb")?;
                cli.cpu_pixel_budget_mb = Some(
                    value
                        .parse()
                        .map_err(|_| format!("invalid --cpu-pixel-budget-mb `{value}`"))?,
                );
            }
            "--cpu-pixel-warm-ticks" => {
                let value = next("--cpu-pixel-warm-ticks")?;
                cli.cpu_pixel_warm_ticks = Some(
                    value
                        .parse()
                        .map_err(|_| format!("invalid --cpu-pixel-warm-ticks `{value}`"))?,
                );
            }
            "--max-gpu-growth" => {
                let value = next("--max-gpu-growth")?;
                cli.thresholds.gpu_mib_per_min = value
                    .parse()
                    .map_err(|_| format!("invalid --max-gpu-growth `{value}`"))?;
            }
            "--max-footprint-growth" => {
                let value = next("--max-footprint-growth")?;
                cli.thresholds.footprint_mib_per_min = value
                    .parse()
                    .map_err(|_| format!("invalid --max-footprint-growth `{value}`"))?;
            }
            "--baseline" => cli.baseline = Some(PathBuf::from(next("--baseline")?)),
            "--compare-ratio" => {
                let value = next("--compare-ratio")?;
                cli.thresholds.compare_ratio = value
                    .parse()
                    .map_err(|_| format!("invalid --compare-ratio `{value}`"))?;
            }
            "--recycle-ratio" => {
                let value = next("--recycle-ratio")?;
                cli.thresholds.recycle_ratio = value
                    .parse()
                    .map_err(|_| format!("invalid --recycle-ratio `{value}`"))?;
            }
            "--latency-ratio" => {
                let value = next("--latency-ratio")?;
                cli.thresholds.latency_ratio = value
                    .parse()
                    .map_err(|_| format!("invalid --latency-ratio `{value}`"))?;
            }
            "--warmup" => {
                let value = next("--warmup")?;
                let secs: u64 = value.parse().map_err(|_| format!("invalid --warmup `{value}`"))?;
                cli.thresholds.warmup = Duration::from_secs(secs);
            }
            "--stall" => {
                let value = next("--stall")?;
                let secs: u64 = value.parse().map_err(|_| format!("invalid --stall `{value}`"))?;
                cli.stall = Duration::from_secs(secs.max(1));
            }
            other => return Err(format!("unknown argument `{other}` (use --help)")),
        }
    }
    Ok(cli)
}

fn run(cli: Cli) -> Result<bool, String> {
    if cli.validate {
        // SAFETY: the environment is only mutated here, before any other thread or Metal device exists.
        unsafe { std::env::set_var("MTL_DEBUG_LAYER", "1") };
    }
    fs::create_dir_all(&cli.out_dir).map_err(|error| format!("create {} failed: {error}", cli.out_dir.display()))?;
    fs::write(cli.out_dir.join("status.txt"), "running\n").map_err(|error| format!("write status.txt: {error}"))?;

    let launch = LaunchOptions {
        data_dir: cli.data_dir.clone(),
        save_dir: cli.save_dir.clone(),
        ..LaunchOptions::default()
    };
    let dirs = HostDirs::resolve(&launch)?;
    if !is_game_data_dir(&dirs.data_root) {
        return Err(format!(
            "game data not found at {}; pass --data <dir>",
            dirs.data_root.display()
        ));
    }
    fs::create_dir_all(&dirs.save_dir).map_err(|error| format!("create save dir failed: {error}"))?;

    let errors = error_log();
    let mut window = MacWindow::create(GAME_TITLE, 1024, 768);
    window.set_title("Euphoria HD — soak");
    let mut ctx = GpuContext::new(&DeviceOptions {
        backends: Some(wgpu::Backends::METAL),
        ..DeviceOptions::default()
    })
    .map_err(|error| format!("Metal adapter/device init failed: {error}"))?;
    ctx.text_storage = false;
    let metallib_dir = euphoria_macos::paths::bundle_resources_dir().map(|res| res.join("metallib"));
    if let Some(dir) = metallib_dir.filter(|path| path.is_dir()) {
        ctx.metallib_dir = Some(dir);
    }
    let adapter = ctx.adapter_info.name.clone();
    let captured = Arc::clone(&errors);
    ctx.device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
        if let Ok(mut log) = captured.lock()
            && log.len() < 10_000
        {
            log.push(error.to_string());
        }
    }));

    let presenter = MetalPresenter::new(&ctx, window.content_view_ptr(), window.backing_size())?;
    let mut engine: Engine = build_game_engine(&dirs, &ctx)?;
    if cli.horizon_budgets {
        let renderer = engine
            .wgpu_renderer_mut()
            .ok_or("the soak needs the wgpu renderer to apply the Horizon budgets")?;
        let texture_store = renderer.gpu_budgets().texture_store;
        renderer.set_gpu_budgets(&yu_render::wgpu::GpuBudgets {
            texture_store,
            ..yu_render::wgpu::GpuBudgets::HORIZON
        });
        eprintln!(
            "[soak] Horizon budgets applied: {:?}",
            yu_render::wgpu::GpuBudgets::HORIZON
        );
    }
    let budgets = scenarios::BudgetOverrides {
        asset_cache_mb: cli.asset_cache_mb,
        prefetch_mb: cli.prefetch_mb,
        cpu_pixel_budget_mb: cli.cpu_pixel_budget_mb,
        cpu_pixel_warm_ticks: cli.cpu_pixel_warm_ticks,
    };
    budgets.apply(&mut engine);
    install_builtin_cursors(&mut window);
    if let Err(error) = yu_host::create::prewarm_engine_assets(&mut engine) {
        eprintln!("[soak] asset prewarm failed: {error}");
    }

    let csv = File::create(cli.out_dir.join("soak.csv")).map_err(|error| format!("create soak.csv failed: {error}"))?;
    let frame_interval = (!cli.fast).then(|| Duration::from_micros(16_666));
    let options = Options {
        present: cli.present,
        frame_interval,
        sample_every: cli.sample_every,
        stall_timeout: cli.stall,
        only: cli.only.clone(),
        budgets,
    };
    let mut soak = Soak::new(
        engine,
        presenter,
        ctx,
        window,
        options,
        errors,
        Some(BufWriter::new(csv)),
    );
    soak.write_csv_header()?;
    eprintln!(
        "[soak] tier {}{} budget {}s adapter {adapter} metal={} asset_cache={:?} MiB prefetch={:?} MiB",
        cli.tier.name,
        if cli.scaled { " (scaled)" } else { "" },
        cli.total.as_secs(),
        metrics::metal_allocated_bytes().map_or(0, |bytes| bytes / 1_048_576),
        cli.asset_cache_mb,
        cli.prefetch_mb
    );
    soak.warmup()?;
    soak.run(&cli.tier, cli.total)?;

    let info = RunInfo {
        tier: format!("{}{}", cli.tier.name, if cli.scaled { " (scaled)" } else { "" }),
        adapter,
        data_dir: dirs.data_root.display().to_string(),
        pacing: if cli.fast { "unpaced" } else { "60 fps" }.to_string(),
        present: cli.present,
        budgets: if cli.horizon_budgets { "horizon" } else { "host" }.to_string(),
        sample_every: cli.sample_every,
        total: cli.total,
    };
    let table = report::scenario_table(&soak.rows, &soak.scenarios, &cli.thresholds);
    let verdicts = report::verdicts(&soak.rows, &table, &soak.scenarios, &soak.failures, &cli.thresholds);
    let mut verdicts = verdicts;
    if let Some(baseline) = &cli.baseline {
        let baseline_rows = compare::read_csv(&baseline.join("soak.csv"))?;
        let (comparisons, md) = compare::compare(&baseline_rows, &soak.rows, cli.thresholds.compare_ratio);
        compare::write_compare(&cli.out_dir, &md)?;
        verdicts.extend(comparisons);
    }
    let passed = report::write_report(
        &cli.out_dir,
        &info,
        &report::ReportContext {
            thresholds: &cli.thresholds,
            failures: &soak.failures,
            scenarios: &soak.scenarios,
        },
        &soak.rows,
        &table,
        &verdicts,
    )?;
    fs::write(cli.out_dir.join("status.txt"), "complete\n").map_err(|error| format!("write status.txt: {error}"))?;
    for verdict in &verdicts {
        eprintln!(
            "[soak] {:>4} {} — {}",
            match verdict.status {
                report::Status::Pass => "PASS",
                report::Status::Fail => "FAIL",
                report::Status::Inconclusive => "n/a",
            },
            verdict.criterion,
            verdict.detail
        );
    }
    eprintln!(
        "[soak] {} — report at {}",
        if passed { "PASS" } else { "FAIL" },
        cli.out_dir.display()
    );
    Ok(passed)
}
