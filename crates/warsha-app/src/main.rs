//! The Warsha window. GPUI is only built on Windows; elsewhere this program only says so.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod config;
#[cfg(windows)]
mod measure;
#[cfg(windows)]
mod open;
#[cfg(windows)]
mod question;
#[cfg(windows)]
mod terminal;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod window;
#[cfg(windows)]
mod workbench;

#[cfg(windows)]
fn main() {
    window::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("{} runs on Windows only.", warsha_core::APP_NAME);
    std::process::exit(1);
}
