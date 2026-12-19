use crate::{config::Config, native::wide};
use std::io;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const POLICY: &str = "Software\\Policies\\Microsoft\\TabletPC";
const VALUE: &str = "DisableSnippingTool";
const OWNER: &str = "Software\\Srez\\Snipping";
const MARKER: &str = "PolicyOwned";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Policy,
    Shortcut,
    External,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Available,
    Blocked,
    Managed,
    Unreadable,
}

pub fn status() -> Status {
    let read = || -> io::Result<Status> {
        let own = value(HKEY_CURRENT_USER, OWNER, MARKER)? == Some(1);
        let user = value(HKEY_CURRENT_USER, POLICY, VALUE)?;
        let machine = value(HKEY_LOCAL_MACHINE, POLICY, VALUE)?;
        Ok(
            if machine.is_some() || (user.is_some() && !(own && user == Some(1))) {
                Status::Managed
            } else if own && user == Some(1) {
                Status::Blocked
            } else {
                Status::Available
            },
        )
    };
    read().unwrap_or(Status::Unreadable)
}

pub fn restore() -> io::Result<Effect> {
    let own = value(HKEY_CURRENT_USER, OWNER, MARKER)? == Some(1);
    let read = |root| value(root, POLICY, VALUE);
    let user = if own {
        read(HKEY_CURRENT_USER)?
    } else {
        read(HKEY_CURRENT_USER).ok().flatten()
    };
    if own {
        if user == Some(1) {
            delete(POLICY, VALUE)?;
            refresh();
        }
        delete(OWNER, MARKER)?;
    }
    let external = read(HKEY_LOCAL_MACHINE).ok().flatten() == Some(1) || (!own && user == Some(1));
    Ok(if external {
        Effect::External
    } else if own && user == Some(1) {
        Effect::Policy
    } else {
        Effect::Shortcut
    })
}

pub fn maintenance(argument: &str) -> Option<i32> {
    if argument == "--remove-snipping-policy" {
        return Some(if restore().is_ok() { 0 } else { 4 });
    }
    if argument != "--setup-win-shift-s" {
        return None;
    }
    // Called only for explicit fresh-install consent. Never add, set, or
    // remove Windows policies here; the existing settings remain intact.
    let path = Config::path();
    let mut config = Config::load(&path);
    config.take_snipping_shortcut = true;
    Some(if std::fs::create_dir_all(path.parent().expect("settings path has a parent"))
        .and_then(|_| config.save(&path))
        .is_ok()
    { 0 } else { 4 })
}

pub fn installed_folder() -> Option<std::path::PathBuf> {
    string(HKEY_CURRENT_USER, "Software\\Srez\\Install", "Path")
        .map(std::path::PathBuf::from)
        .filter(|folder| folder.join("Srez.exe").is_file())
}

fn string(root: HKEY, path: &str, name: &str) -> Option<String> {
    let mut buffer = vec![0_u16; 32768];
    let mut bytes = (buffer.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            root,
            wide(path).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let end = buffer.iter().position(|&n| n == 0)?;
    Some(String::from_utf16_lossy(&buffer[..end]))
}

fn value(root: HKEY, path: &str, name: &str) -> io::Result<Option<u32>> {
    let mut data = 0_u32;
    let mut length = 4;
    let status = unsafe {
        RegGetValueW(
            root,
            wide(path).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut data).cast(),
            &mut length,
        )
    };
    match status {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
        ERROR_SUCCESS => Ok(Some(data)),
        code => Err(io::Error::from_raw_os_error(code as i32)),
    }
}

fn delete(path: &str, name: &str) -> io::Result<()> {
    let status =
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(path).as_ptr(), wide(name).as_ptr()) };
    if matches!(
        status,
        ERROR_SUCCESS | ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND
    ) {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    }
}

fn refresh() {
    let policy = wide("Policy");
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            policy.as_ptr() as LPARAM,
            SMTO_ABORTIFHUNG,
            60,
            null_mut(),
        );
    }
}
