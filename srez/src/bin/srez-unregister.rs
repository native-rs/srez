//! MSI commit action. Embedded, not installed and not used on major upgrade.
//! Run as the installing user after successful removal, so MSI rollback does not lose a live marker.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
#[path = "../registration.rs"]
mod registration;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    let mut args = std::env::args_os().skip(1);
    let Some(owner) = args.next() else { return std::process::ExitCode::FAILURE };
    if args.next().is_some() { return std::process::ExitCode::FAILURE; }
    match registration::unregister(std::path::Path::new(&owner)) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(_) => std::process::ExitCode::FAILURE,
    }
}

#[cfg(not(windows))]
fn main() { }
