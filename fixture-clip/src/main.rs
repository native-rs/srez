#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|s| s == "--native-register")
    {
        std::process::exit(i32::from(
            native_contracts::runtime::register_self("native.clip").is_err(),
        ));
    }
    win::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Clip runs on Windows.");
}
