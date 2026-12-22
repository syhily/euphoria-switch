#[cfg(target_os = "horizon")]
fn main() {
    euphoria_switch::logger::init_default();
    euphoria_switch::horizon::install_exception_handler();
    let _ = std::fs::create_dir_all(euphoria_switch::SWITCH_DIAG_DIR);
    log::info!("euphoria-switch starting");
    std::panic::set_hook(Box::new(|info| {
        log::error!("panic: {info}");
        log::logger().flush();
        let _ = std::fs::create_dir_all(euphoria_switch::SWITCH_DIAG_DIR);
        let _ = std::fs::write(euphoria_switch::SWITCH_ERROR_FILE, info.to_string());
        euphoria_switch::horizon::immediate_exit();
    }));
    if let Err(error) = euphoria_switch::app::run() {
        log::error!("fatal run error: {error}");
        log::logger().flush();
        euphoria_switch::report_error(&error);
        euphoria_switch::horizon::immediate_exit();
    }
}

#[cfg(not(target_os = "horizon"))]
fn main() {}
