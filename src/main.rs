// No console window behind the application.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod ui;

#[cfg(windows)]
fn main() {
    if let Err(error) = ui::run() {
        parapar::platform::windows::show_error(&format!("Parapar could not start.\n\n{error:#}"));
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Parapar runs on Windows only for now.");
    std::process::exit(1);
}
