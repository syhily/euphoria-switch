use euphoria_linux::paths::CliAction;
use euphoria_linux::paths::application_support_dir;
use euphoria_linux::paths::help_text;
use euphoria_linux::paths::parse_launch_args;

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
    let options = match parse_launch_args(std::env::args_os().skip(1)) {
        Ok(CliAction::Help) => {
            println!("{}", help_text());
            return;
        }
        Ok(CliAction::Run(launch)) => euphoria_linux::app::RunOptions { launch },
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(2);
        }
    };

    let _ = log::set_logger(&LOGGER);
    log::set_max_level(log::LevelFilter::Info);

    std::panic::set_hook(Box::new(|info| {
        eprintln!("panic: {info}");
        let support = application_support_dir();
        let _ = std::fs::create_dir_all(&support);
        let _ = std::fs::write(support.join("error.txt"), format!("{info}\n"));
    }));

    if let Err(error) = euphoria_linux::app::run(options) {
        eprintln!("Euphoria_HD: {error}");
        let support = application_support_dir();
        let _ = std::fs::create_dir_all(&support);
        let _ = std::fs::write(support.join("error.txt"), &error);
        std::process::exit(1);
    }
}
