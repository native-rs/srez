use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use serde::Deserialize;
use std::num::NonZeroIsize;
use std::sync::mpsc::{self, Receiver};
use wry::{MemoryUsageLevel, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

struct Host(NonZeroIsize);
impl HasWindowHandle for Host {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let win = Win32WindowHandle::new(self.0);
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(win)) })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Setting {
    WinV,
    Startup,
    Pause,
    Clear,
    Exit,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Command {
    Ready,
    Copy { id: u64 },
    EntryMenu { id: u64, x: i32, y: i32 },
    Settings,
    Update,
    ChangeSetting { setting: Setting },
    Close,
    Drag,
    Search { query: String },
    Filter { view: String },
    Previews { ids: Vec<u64> },
    Probe { result: serde_json::Value },
}

pub struct Panel {
    view: WebView,
    inbox: Receiver<Command>,
}

impl Panel {
    pub fn new(hwnd: HWND, demo: bool) -> wry::Result<Self> {
        let host = Host(NonZeroIsize::new(hwnd as isize).unwrap());
        let file = include_str!("../../ui/index.html")
            .replace(
                "__FONT__",
                &STANDARD.encode(include_bytes!("../../assets/inter-ui.ttf")),
            )
            .replace(
                "__ICON__",
                &STANDARD.encode(include_bytes!("../../assets/buffer-64.png")),
            )
            .replace(
                "__STYLE__",
                concat!(
                    include_str!("../../ui/native-ui.v2.css"),
                    "\n",
                    include_str!("../../ui/style.css")
                ),
            )
            .replace("__SCRIPT__", include_str!("../../ui/script.js"));
        let (sender, inbox) = mpsc::channel();
        let receiver = hwnd as usize;
        let mut context = wry::WebContext::new(Some(store::directory().join(if demo {
            "webview-preview"
        } else {
            "webview"
        })));
        let view = WebViewBuilder::new_with_web_context(&mut context)
            .with_html(file)
            .with_transparent(true)
            .with_background_color((0, 0, 0, 0))
            .with_browser_accelerator_keys(false)
            .with_default_context_menus(false)
            .with_devtools(false)
            .with_autoplay(false)
            .with_navigation_handler(|url| {
                url == "about:blank" || url.starts_with("data:text/html")
            })
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_ipc_handler(move |request| {
                if request.body().len() > 8192 {
                    return;
                }
                if let Ok(command) = serde_json::from_str(request.body()) {
                    if sender.send(command).is_ok() {
                        unsafe {
                            PostMessageW(receiver as HWND, WEB, 0, 0);
                        }
                    }
                }
            })
            .build_as_child(&host)?;
        let panel = Self { view, inbox };
        panel.resize(hwnd);
        Ok(panel)
    }

    pub fn resize(&self, hwnd: HWND) {
        let mut rect: RECT = unsafe { zeroed() };
        unsafe {
            GetClientRect(hwnd, &mut rect);
        }
        let _ = self.view.set_bounds(wry::Rect {
            position: wry::dpi::PhysicalPosition::new(0, 0).into(),
            size: wry::dpi::PhysicalSize::new(rect.right.max(1) as u32, rect.bottom.max(1) as u32)
                .into(),
        });
    }

    pub fn visibility(&self, visible: bool) {
        if visible {
            let _ = self.view.set_memory_usage_level(MemoryUsageLevel::Normal);
        }
        let _ = self.view.set_visible(visible);
        if !visible {
            let _ = self.view.set_memory_usage_level(MemoryUsageLevel::Low);
        }
    }

    pub fn focus(&self) {
        let _ = self.view.focus();
    }
    pub fn command(&self) -> Option<Command> {
        self.inbox.try_recv().ok()
    }
    pub fn execute(&self, source: &str) {
        let _ = self.view.evaluate_script(source);
    }
    pub fn send(&self, method: &str, data: &impl serde::Serialize) {
        if let Ok(json) = serde_json::to_string(data) {
            self.execute(&format!("window.buffer?.{method}({json})"));
        }
    }
}
