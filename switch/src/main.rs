#[cfg(target_os = "horizon")]
fn main() {
    euphoria_switch::horizon::install_exception_handler();
    let _ = std::fs::create_dir_all(euphoria_switch::SWITCH_DIAG_DIR);
    std::panic::set_hook(Box::new(|info| {
        let _ = std::fs::create_dir_all(euphoria_switch::SWITCH_DIAG_DIR);
        let _ = std::fs::write(euphoria_switch::SWITCH_ERROR_FILE, info.to_string());
        euphoria_switch::horizon::immediate_exit();
    }));
    if let Err(error) = euphoria_switch::app::run() {
        euphoria_switch::report_error(&error);
        euphoria_switch::horizon::immediate_exit();
    }
}

#[cfg(not(target_os = "horizon"))]
fn main() {}
