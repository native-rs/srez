use super::{DARK, LIGHT, Palette};
#[cfg(windows)]
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(windows)]
static DARK_MODE: AtomicBool = AtomicBool::new(false);

// Called at window creation and when Windows broadcasts a settings change.
// Never read the registry during painting or animation.
#[cfg(windows)]
pub fn refresh_theme() {
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW,
    };
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut value = 1u32;
    let mut length = 4;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize").as_ptr(),
            wide("AppsUseLightTheme").as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut value).cast(),
            &mut length,
        )
    };
    DARK_MODE.store(result == 0 && value == 0, Ordering::Relaxed);
}

#[cfg(not(windows))]
pub fn refresh_theme() {}

/// The application can override its palette without making the installer depend on Core.
#[cfg(windows)]
pub fn set_dark_mode(dark: bool) {
    DARK_MODE.store(dark, Ordering::Relaxed);
}

pub fn current() -> Palette {
    #[cfg(windows)]
    let dark = DARK_MODE.load(Ordering::Relaxed);
    #[cfg(not(windows))]
    let dark = std::env::var("SREZ_PREVIEW_THEME").as_deref() == Ok("dark");
    if dark { DARK } else { LIGHT }
}
