use std::path::PathBuf;

use euphoria_macos::app::RunOptions;

struct StderrLogger;

impl log::Log for StderrLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Info
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            eprintln!("[{}] {}: {}", record.level(), record.target(), record.args());
        }
    }

    fn flush(&self) {}
}

static LOGGER: StderrLogger = StderrLogger;

fn main() {
    let options = match parse_args() {
        Ok(options) => options,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(2);
        }
    };

    let _ = log::set_logger(&LOGGER);
    log::set_max_level(log::LevelFilter::Info);

    std::panic::set_hook(Box::new(|info| {
        eprintln!("panic: {info}");
        let support = euphoria_macos::paths::application_support_dir();
        let _ = std::fs::create_dir_all(&support);
        let _ = std::fs::write(support.join("error.txt"), format!("{info}\n"));
    }));

    if let Err(error) = euphoria_macos::app::run(options) {
        eprintln!("euphoria-macos: {error}");
        let support = euphoria_macos::paths::application_support_dir();
        let _ = std::fs::create_dir_all(&support);
        let _ = std::fs::write(support.join("error.txt"), &error);
        std::process::exit(1);
    }
}

fn parse_args() -> Result<RunOptions, String> {
    let mut options = RunOptions::default();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "-NSDocumentRevisionsDebugMode" || arg.to_string_lossy().starts_with("-psn_") {
            let _ = args.next();
            continue;
        }
        let text = arg.to_str().ok_or("non-UTF-8 argument")?;
        match text {
            "--data" => {
                options.launch.data_dir = Some(PathBuf::from(args.next().ok_or("--data requires a directory path")?));
            }
            "--save" => {
                options.launch.save_dir = Some(PathBuf::from(args.next().ok_or("--save requires a directory path")?));
            }
            "--resources" => {
                options.launch.resources_dir = Some(PathBuf::from(
                    args.next().ok_or("--resources requires a directory path")?,
                ));
            }
            "--true-names" => options.launch.true_names = true,
            "--self-test" => {
                let count = args
                    .next()
                    .and_then(|value| value.to_str().and_then(|s| s.parse::<u32>().ok()))
                    .unwrap_or(120);
                options.self_test_frames = Some(count.max(1));
            }
            "--screenshot" => {
                options.screenshot = Some(PathBuf::from(args.next().ok_or("--screenshot requires a file path")?));
            }
            "--visual-audit" => {
                options.visual_audit = Some(PathBuf::from(
                    args.next().ok_or("--visual-audit requires an output directory")?,
                ));
            }
            "--help" | "-h" => {
                println!(
                    "euphoria-macos — native macOS host (AppKit + Metal + CoreAudio)\n\
                     \n\
                     Options:\n\
                       --data <dir>       Game data directory (contains pac/*.ypf)\n\
                       --save <dir>       Save directory (default: ~/Library/Application Support/Euphoria HD/save)\n\
                       --resources <dir>  Reserved directory option\n\
                       --true-names       Show true character names\n\
                       --self-test <n>    Run n frames on Metal and exit (smoke verification)\n\
                       --screenshot <png> Write engine screenshot during --self-test\n\
                       --visual-audit <dir> Run frame-by-frame Metal visual audit and write screenshots/report\n\
                     \n\
                     Controls (aligned with the original Windows game):\n\
                       Left click / Return / Space  advance text\n\
                       Right click / Delete         close message window\n\
                       Backspace                    message log (backlog)\n\
                       Ctrl (hold)                  skip text\n\
                       A auto / S quick save / L quick load\n\
                       Shift+S save menu / Shift+L load menu\n\
                       C config / T title / H or F12 shortcut list\n\
                       Esc                          exit to Dock (tray mode: silent background, menu-bar restore)\n\
                       Yellow window button         exit to Dock (same as Esc, script _WINDOW_EXEC_MIN)\n\
                       Click Dock icon              restore window from tray/Dock mode\n\
                       Menu-bar status icon         Restore / About / Quit menu from original scripts\n\
                       Option+Enter                 toggle window / fullscreen (script KEY_ALT + KEY_ENTER)\n\
                       Cmd+Q / red close button     quit via the game's own confirmation dialog\n"
                );
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument `{other}` (use --help)")),
        }
    }
    Ok(options)
}
