#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod win_main;

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    win_main::run_process();
}
