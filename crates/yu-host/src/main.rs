fn main() {
    #[cfg(target_os = "horizon")]
    {
        yu_horizon::install_exception_handler();
        let _ = std::fs::create_dir_all("sdmc:/switch/euphoria");
        std::panic::set_hook(Box::new(|info| {
            let _ = std::fs::create_dir_all("sdmc:/switch/euphoria");
            let _ = std::fs::write("sdmc:/switch/euphoria/error.txt", info.to_string());
            unsafe {
                // SAFETY: _exit terminates the process after diagnostics are flushed, bypassing panic abort.
                libc::_exit(0)
            };
        }));
    }
    if let Err(error) = yu_host::run() {
        yu_host::report_error(&error);
        #[cfg(target_os = "horizon")]
        unsafe {
            // SAFETY: exit cleanly to the HOME menu after writing error.txt instead of aborting or exit(2).
            libc::_exit(0)
        };
    }
}
