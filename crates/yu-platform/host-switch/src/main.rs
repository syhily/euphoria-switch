fn main() {
    if let Err(error) = yu_host_switch::run() {
        yu_host_switch::report_error(&error);
        std::process::exit(2);
    }
}
