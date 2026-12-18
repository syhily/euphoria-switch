fn main() {
    #[cfg(target_os = "horizon")]
    std::panic::set_hook(Box::new(|info| {
        let _ = std::fs::create_dir_all("sdmc:/switch/euphoria");
        let _ = std::fs::write("sdmc:/switch/euphoria/error.txt", info.to_string());
    }));
    if let Err(error) = yu_host_switch::run() {
        yu_host_switch::report_error(&error);
        std::process::exit(2);
    }
}
