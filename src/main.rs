// No console window behind the application.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod ui;

#[cfg(windows)]
fn main() {
    use parapar::platform::windows::{monitor, show_error};
    // These run in a copy with administrator rights that ends right after.
    let (what, result) = match std::env::args().nth(1).as_deref() {
        Some(monitor::INSTALL_OPTION) => ("The display driver was not installed.", monitor::install_driver()),
        Some(monitor::REMOVE_OPTION) => ("The display driver was not removed.", monitor::remove_driver()),
        _ => ("Parapar could not start.", ui::run()),
    };
    if let Err(error) = result {
        show_error(&format!("{what}\n\n{error:#}"));
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Parapar runs on Windows only for now.");
    std::process::exit(1);
}
