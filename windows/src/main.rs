#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
mod win_main {
use std::path::PathBuf;

use euphoria_windows::app::RunOptions;
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};

struct FileLogger {
    file: std::sync::Mutex<Option<std::fs::File>>,
}

impl log::Log for FileLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Info
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            if let Ok(mut guard) = self.file.lock() {
                if let Some(f) = guard.as_mut() {
                    use std::io::Write;
                    let _ = writeln!(f, "[{}] {}: {}", record.level(), record.target(), record.args());
                    let _ = f.flush();
                }
            }
            if std::env::var_os("EUPHORIA_STDERR_LOG").is_some() {
                eprintln!("[{}] {}: {}", record.level(), record.target(), record.args());
            }
        }
    }

    fn flush(&self) {
        if let Ok(mut guard) = self.file.lock() {
            if let Some(f) = guard.as_mut() {
                use std::io::Write;
                let _ = f.flush();
            }
        }
    }
}

    pub fn run_process() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        show_help();
        return;
    }

    let options = match parse_args(&args) {
        Ok(options) => options,
        Err(e) => {
            show_error("Euphoria HD", &e);
            std::process::exit(2);
        }
    };

    let support = euphoria_windows::paths::support_dir();
    let _ = std::fs::create_dir_all(&support);
    let log_file = std::fs::File::create(support.join("euphoria.log")).ok();
    let logger: &'static FileLogger = Box::leak(Box::new(FileLogger {
        file: std::sync::Mutex::new(log_file),
    }));
    let _ = log::set_logger(logger);
    log::set_max_level(log::LevelFilter::Info);

    let support_panic = support.clone();
    std::panic::set_hook(Box::new(move |info| {
        let msg = format!("panic: {info}\n");
        let _ = std::fs::write(support_panic.join("error.txt"), &msg);
        let _ = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(support_panic.join("euphoria.log"))
            .and_then(|mut f| {
                use std::io::Write;
                f.write_all(msg.as_bytes())
            });
    }));

    if let Err(error) = euphoria_windows::app::run(options) {
        log::error!("{error}");
        let _ = std::fs::write(support.join("error.txt"), &error);
        if std::env::var_os("EUPHORIA_NO_ERROR_BOX").is_none() {
            show_error("Euphoria HD - 启动失败", &error);
        }
        std::process::exit(1);
    }
}

fn show_error(title: &str, message: &str) {
    unsafe {
        let t: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        let m: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
        MessageBoxW(std::ptr::null_mut(), m.as_ptr(), t.as_ptr(), MB_OK | MB_ICONERROR);
    }
}

fn show_help() {
    let text = "Euphoria HD (Windows)\r\n\
        \r\n\
        用法：把 Euphoria HD.exe 放到游戏目录（包含 pac\\*.ypf 的目录）下运行，\r\n\
        或用 --data <游戏目录> 指定游戏数据。\r\n\
        \r\n\
        选项：\r\n\
          --data <dir>      游戏数据目录（含 pac/*.ypf）\r\n\
          --save <dir>      存档目录（默认 %APPDATA%\\Euphoria\\save）\r\n\
          --true-names      剧情回顾中显示真名\r\n\
          --no-audio        关闭声音输出\r\n\
          --self-test <n>   跑 n 帧自检后退出（测试用）\r\n\
          --screenshot <p>  自检结束时输出画面 PNG（测试用）\r\n\
        \r\n\
        按键与原版 Windows 一致：Esc 最小化到系统托盘（默认 ESCMODE=0，可在设置中改为伪装画面），\r\n\
        Alt+Enter 切换全屏，Enter/Space 推进文本，右键/Delete 关闭文本框，Backspace 消息记录，\r\n\
        Ctrl 按住快进，C 设置（右键关闭），H/F12 快捷键帮助，Shift+S 存档、Shift+L 读档、S 快存、L 快读。";
    unsafe {
        let t: Vec<u16> = "Euphoria HD".encode_utf16().chain(std::iter::once(0)).collect();
        let m: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        MessageBoxW(std::ptr::null_mut(), m.as_ptr(), t.as_ptr(), MB_OK);
    }
}

fn parse_args(args: &[String]) -> Result<RunOptions, String> {
    let mut options = RunOptions::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--data" => {
                i += 1;
                options.launch.data_dir = Some(PathBuf::from(args.get(i).ok_or("--data requires a path")?));
            }
            "--save" => {
                i += 1;
                options.launch.save_dir = Some(PathBuf::from(args.get(i).ok_or("--save requires a path")?));
            }
            "--true-names" => options.launch.true_names = true,
            "--no-audio" => options.no_audio = true,
            "--self-test" => {
                i += 1;
                let count = args
                    .get(i)
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(120);
                options.self_test_frames = Some(count.max(1));
            }
            "--screenshot" => {
                i += 1;
                options.screenshot = Some(PathBuf::from(args.get(i).ok_or("--screenshot requires a path")?));
            }
            other => return Err(format!("未知参数 `{other}`")),
        }
        i += 1;
    }
    Ok(options)
}
}

#[cfg(windows)]
fn main() {
    win_main::run_process();
}
