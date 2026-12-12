mod clip;
mod panel;
mod store;
mod thumbs;
mod update;

use rust_clipboard::{Entry, Format, History, Kind, Payload};
use serde::Serialize;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::time::Instant;
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{DataExchange::*, LibraryLoader::*, Registry::*, Threading::*},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    w,
};

const CLASS: *const u16 = w!("Buffer.Clipboard.Panel");
const DEMO: *const u16 = w!("Buffer.Clipboard.Preview");
const SREZ_REVISION: u32 = WM_APP + 51;
const SET_PAUSE: u32 = WM_APP + 52;
const OPEN: u32 = WM_APP + 1;
const TRAY: u32 = WM_APP + 2;
const SAVED: u32 = WM_APP + 3;
const EXIT: u32 = WM_APP + 4;
const READY: u32 = WM_APP + 5;
const DISMISS: u32 = WM_APP + 6;
const INITIAL_READ: u32 = WM_APP + 7;
const WEB: u32 = WM_APP + 8;
const UPDATE_CHECK: u32 = WM_APP + 9;
const UPDATE_EVENT: u32 = WM_APP + 10;
const TEST: u32 = WM_APP + 12;
const CLIP_RETRY: usize = 2;
const COPY_RETRY: usize = 3;
const UPDATE_TIMER: usize = 4;
const OPEN_KEY: i32 = 1;
const NEXT_KEY: i32 = 2;
const WIDTH: i32 = 420;
const HEIGHT: i32 = 493;

thread_local! {
    static APP:RefCell<Option<App>>=const{RefCell::new(None)};
    static HOOK_WINDOW:Cell<HWND>=const{Cell::new(null_mut())};
    static OPEN_ON_START: Cell<bool> = const { Cell::new(false) };
    static SWALLOW_V:Cell<bool>=const{Cell::new(false)};
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn wide_path(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|app| {
        app.try_borrow_mut()
            .ok()
            .and_then(|mut slot| slot.as_mut().map(f))
    })
}

pub fn run() {
    unsafe {
        let demo = std::env::args_os().any(|a| a == "--preview");
        let exit = std::env::args_os().any(|a| a == "--exit");
        let pause = match std::env::args().nth(1).as_deref() {
            Some("--native-pause") => Some(true),
            Some("--native-resume") => Some(false),
            _ => None,
        };
        let background = pause.is_some() || std::env::args_os().any(|a| a == "--background");
        if exit {
            let hwnd = FindWindowW(CLASS, null());
            if !hwnd.is_null() {
                PostMessageW(hwnd, EXIT, 0, 0);
            }
            return;
        }
        let mutex = if demo {
            null_mut()
        } else {
            CreateMutexW(null(), 0, w!("Local\\Buffer.Clipboard"))
        };
        if !demo && (mutex.is_null() || GetLastError() == ERROR_ALREADY_EXISTS) {
            let hwnd = FindWindowW(CLASS, null());
            if !hwnd.is_null() && pause.is_some() {
                PostMessageW(hwnd, SET_PAUSE, usize::from(pause.unwrap_or_default()), 0);
            } else if !hwnd.is_null() && !background {
                PostMessageW(hwnd, OPEN, 0, 0);
            }
            if !mutex.is_null() {
                CloseHandle(mutex);
            }
            return;
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let module = GetModuleHandleW(null());
        let mark = include_bytes!("../../assets/buffer-32.png");
        let icon =
            CreateIconFromResourceEx(mark.as_ptr(), mark.len() as u32, 1, 0x30000, 32, 32, 0);
        let class = if demo { DEMO } else { CLASS };
        let spec = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: module,
            hIcon: icon,
            hbrBackground: GetStockObject(BLACK_BRUSH) as HBRUSH,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class,
            ..zeroed()
        };
        RegisterClassW(&spec);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class,
            w!("Clip · История буфера"),
            WS_POPUP | WS_BORDER | WS_CLIPCHILDREN,
            0,
            0,
            WIDTH,
            HEIGHT,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if hwnd.is_null() {
            MessageBoxW(
                null_mut(),
                w!("Не удалось открыть приложение."),
                w!("Clip"),
                MB_ICONERROR,
            );
            if !mutex.is_null() {
                CloseHandle(mutex);
            }
            return;
        }

        let panel = match panel::Panel::new(hwnd, demo) {
            Ok(panel) => panel,
            Err(error) => {
                let text = wide(&format!(
                    "Не удалось запустить интерфейс WebView2.\n{error}"
                ));
                MessageBoxW(null_mut(), text.as_ptr(), w!("Clip"), MB_ICONERROR);
                DestroyWindow(hwnd);
                if !icon.is_null() {
                    DestroyIcon(icon);
                }
                if !mutex.is_null() {
                    CloseHandle(mutex);
                }
                return;
            }
        };
        let mut app = App::new(hwnd, icon, demo, panel);
        if !demo {
            app.paused = pause.unwrap_or(false);
            app.listen = AddClipboardFormatListener(hwnd) != 0;
            app.fallback = RegisterHotKey(
                hwnd,
                OPEN_KEY,
                MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                b'V' as u32,
            ) != 0;
            app.queue_key = RegisterHotKey(
                hwnd,
                NEXT_KEY,
                MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                b'B' as u32,
            ) != 0;
            if app.win_v {
                app.hook = enable_hook(hwnd);
            }
            app.tray(NIM_ADD);
        }
        APP.with(|state| *state.borrow_mut() = Some(app));
        PostMessageW(hwnd, WEB, 0, 0);
        if !demo {
            PostMessageW(hwnd, INITIAL_READ, 0, 0);
            PostMessageW(hwnd, UPDATE_CHECK, 0, 0);
            SetTimer(hwnd, UPDATE_TIMER, update::INTERVAL_MS, None);
        }
        if !background || OPEN_ON_START.with(|open| open.take()) {
            PostMessageW(hwnd, OPEN, 0, 0);
        }
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        APP.with(|state| {
            state.borrow_mut().take();
        });
        if !icon.is_null() {
            DestroyIcon(icon);
        }
        if !mutex.is_null() {
            CloseHandle(mutex);
        }
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCCALCSIZE {
        // Keep the frame style for DWM without reducing the WebView's client area.
        return 0;
    }
    if msg == WM_NCHITTEST {
        return HTCLIENT as LRESULT;
    }
    if msg == OPEN && APP.with(|app| app.try_borrow().is_ok_and(|state| state.is_none())) {
        OPEN_ON_START.with(|open| open.set(true));
        return 0;
    }
    if msg == EXIT {
        // Close the WebView controller before Windows destroys its parent.
        with_app(|app| {
            app.web.take();
        });
        unsafe {
            DestroyWindow(hwnd);
        }
        return 0;
    }
    if msg == WM_DESTROY {
        with_app(|app| app.shutdown());
        unsafe {
            PostQuitMessage(0);
        }
        return 0;
    }
    with_app(|app| app.message(msg, wp, lp))
        .flatten()
        .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wp, lp) })
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum View {
    All,
    Text,
    Image,
    File,
    Queue,
}

impl View {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "all" => Self::All,
            "text" => Self::Text,
            "image" => Self::Image,
            "file" => Self::File,
            "queue" => Self::Queue,
            _ => return None,
        })
    }
}

#[derive(Serialize)]
struct Row {
    id: u64,
    title: String,
    time: u64,
    pinned: bool,
    kind: View,
}

#[derive(Serialize)]
struct PanelState {
    rows: Vec<Row>,
    view: View,
    queue: usize,
    reset: bool,
    open: bool,
    status: &'static str,
    #[serde(rename = "queueKey")]
    queue_key: bool,
}

#[derive(Serialize)]
struct Settings {
    win_v: bool,
    startup: bool,
    paused: bool,
}

struct Restore {
    id: u64,
    plain: bool,
    queue: bool,
    attempts: u8,
}
struct App {
    hwnd: HWND,
    icon: HICON,
    old_focus: HWND,
    web: Option<panel::Panel>,
    web_ready: bool,
    open_requested: bool,
    history: History,
    writer: Option<store::Writer>,
    formats: clip::Formats,
    images: thumbs::Thumbnails,
    requested_previews: Vec<u64>,
    view: View,
    query: String,
    queue: VecDeque<u64>,
    position: Option<(i32, i32)>,
    dpi: u32,
    moving: bool,
    open_since: Option<Instant>,
    hook: HHOOK,
    fallback: bool,
    queue_key: bool,
    win_v: bool,
    listen: bool,
    paused: bool,
    sequence: u32,
    clip_retries: u8,
    pending: Option<Restore>,
    taskbar_message: u32,
    disk_error: bool,
    demo: bool,
    status: &'static str,
    updater: update::Updater,
}

impl App {
    fn new(hwnd: HWND, icon: HICON, demo: bool, web: panel::Panel) -> Self {
        let path = store::directory().join("history.dat");
        let data = if demo {
            Ok(example_history())
        } else {
            store::load(&path)
        };
        let disk_error = data.is_err();
        let receiver = hwnd as usize;
        let writer = (!disk_error && !demo).then(|| {
            store::Writer::start(path, move |ok| unsafe {
                PostMessageW(receiver as HWND, SAVED, usize::from(ok), 0);
            })
        });
        Self {
            hwnd,
            icon,
            old_focus: null_mut(),
            web: Some(web),
            web_ready: false,
            open_requested: false,
            history: data.unwrap_or_default(),
            writer,
            formats: clip::Formats::register(),
            images: thumbs::Thumbnails::new(move || unsafe {
                PostMessageW(receiver as HWND, READY, 0, 0);
            }),
            requested_previews: Vec::new(),
            view: View::All,
            query: String::new(),
            queue: VecDeque::new(),
            position: store::load_position(),
            dpi: unsafe { GetDpiForWindow(hwnd) }.max(96),
            moving: false,
            open_since: None,
            hook: null_mut(),
            fallback: false,
            queue_key: false,
            win_v: !store::directory().join("keep-system-win-v").exists(),
            listen: false,
            paused: false,
            sequence: 0,
            clip_retries: 0,
            pending: None,
            taskbar_message: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
            disk_error,
            demo,
            status: "",
            updater: update::Updater::new(hwnd, &store::directory()),
        }
    }

    fn message(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        unsafe {
            match msg {
                OPEN if wp != 0 && IsWindowVisible(self.hwnd) != 0 => self.hide(true),
                OPEN => self.show(),
                DISMISS
                    if !self.demo
                        && !self.moving
                        && self
                            .open_since
                            .is_some_and(|t| t.elapsed().as_millis() > 200)
                        && GetForegroundWindow() != self.hwnd
                        && IsChild(self.hwnd, GetForegroundWindow()) == 0 =>
                {
                    self.hide(false)
                }
                WEB => {
                    while let Some(cmd) = self.web.as_ref().and_then(|web| web.command()) {
                        self.command(cmd);
                    }
                }
                TEST if self.demo => {
                    if let Some(web) = &self.web {
                        web.execute(match wp {
                            1 => "document.getElementById('options').click()",
                            2 => "query.value='Заказ'; query.dispatchEvent(new Event('input',{bubbles:true}))",
                            _ => include_str!("../../ui/probe.js"),
                        });
                    }
                }
                READY => self.image_ready(),
                SAVED => {
                    self.disk_error = wp == 0;
                    self.redraw();
                }
                TRAY if lp as u32 == WM_LBUTTONUP => self.show(),
                TRAY if lp as u32 == NIN_BALLOONUSERCLICK => self.show(),
                TRAY if lp as u32 == WM_RBUTTONUP => self.menu(None, true, None),
                UPDATE_CHECK | WM_TIMER if msg == UPDATE_CHECK || wp == UPDATE_TIMER => {
                    if !self.demo {
                        self.updater.check();
                        self.send_update();
                    }
                }
                UPDATE_EVENT => {
                    while let Some(outcome) = self.updater.next(autostarts()) {
                        match outcome {
                            update::Outcome::Available(version) => self.notify_update(&version),
                            update::Outcome::Installing => {
                                PostMessageW(self.hwnd, EXIT, 0, 0);
                            }
                            update::Outcome::Changed => {}
                        }
                    }
                    self.send_update();
                }
                SET_PAUSE if !self.demo => {
                    self.paused = wp != 0;
                    self.sequence = GetClipboardSequenceNumber();
                    self.redraw();
                    self.send_settings();
                }
                SREZ_REVISION
                    if !self.demo
                        && !self.paused
                        && wp as u32 == GetClipboardSequenceNumber()
                        && self.sequence != wp as u32 =>
                {
                    self.clip_retries = 0;
                    self.capture();
                }
                INITIAL_READ => self.capture(),
                WM_CLIPBOARDUPDATE
                    if !self.paused && self.sequence != GetClipboardSequenceNumber() =>
                {
                    self.clip_retries = 0;
                    self.capture();
                }
                WM_HOTKEY if wp as i32 == OPEN_KEY => {
                    if IsWindowVisible(self.hwnd) != 0 {
                        self.hide(true);
                    } else {
                        self.show();
                    }
                }
                WM_HOTKEY if wp as i32 == NEXT_KEY => self.next(),
                WM_TIMER if wp == CLIP_RETRY => self.capture(),
                WM_TIMER if wp == COPY_RETRY => self.restore(),
                WM_SIZE => {
                    if let Some(web) = &self.web {
                        web.resize(self.hwnd);
                    }
                }
                WM_ENTERSIZEMOVE => self.moving = true,
                WM_EXITSIZEMOVE => {
                    self.moving = false;
                    let mut rect: RECT = zeroed();
                    if GetWindowRect(self.hwnd, &mut rect) != 0 {
                        self.position = Some((rect.left, rect.top));
                        if !self.demo || std::env::var_os("BUFFER_TEST_DIR").is_some() {
                            let _ = store::save_position(rect.left, rect.top);
                        }
                    }
                }
                WM_DPICHANGED => {
                    let dpi = (wp & 0xffff) as u32;
                    if dpi != 0 && self.dpi != dpi {
                        self.dpi = dpi;
                        let rect = &*(lp as *const RECT);
                        self.place(rect.left, rect.top);
                    }
                }
                WM_ACTIVATE if (wp & 0xffff) as u32 == WA_INACTIVE => {
                    PostMessageW(self.hwnd, DISMISS, 0, 0);
                }
                WM_CLOSE => self.hide(true),
                _ if msg == self.taskbar_message && msg != 0 && !self.demo => self.tray(NIM_ADD),
                _ => return None,
            }
        }
        Some(0)
    }

    fn p(&self, value: i32) -> i32 {
        (value * self.dpi as i32 + 48) / 96
    }

    fn command(&mut self, cmd: panel::Command) {
        use panel::Command::*;
        match cmd {
            Ready => {
                self.web_ready = true;
                if self.open_requested {
                    self.show();
                } else if let Some(web) = &self.web {
                    web.visibility(false);
                }
            }
            Copy { id } if self.visible() && self.entry(id).is_some() => {
                self.start_copy(id, false, false)
            }
            EntryMenu { id, x, y } if self.visible() && self.entry(id).is_some() => {
                let mut point = POINT {
                    x: self.p(x.clamp(0, WIDTH)),
                    y: self.p(y.clamp(0, HEIGHT)),
                };
                unsafe {
                    ClientToScreen(self.hwnd, &mut point);
                }
                self.menu(Some(id), false, Some(point));
            }
            Settings if self.visible() => self.send_settings(),
            Update if self.visible() && !self.demo => {
                self.updater.activate();
                self.send_update();
            }
            ChangeSetting { setting } if self.visible() => self.change_setting(setting),
            Close => self.hide(true),
            Drag if self.visible() => unsafe {
                ReleaseCapture();
                let mut point: POINT = zeroed();
                GetCursorPos(&mut point);
                let packed = ((point.y as u16 as isize) << 16) | (point.x as u16 as isize);
                PostMessageW(self.hwnd, WM_NCLBUTTONDOWN, HTCAPTION as usize, packed);
            },
            Search { query } if self.visible() => {
                self.query = query.chars().take(512).collect();
                self.refresh(true);
            }
            Filter { view } if self.visible() => {
                if let Some(view) = View::parse(&view) {
                    self.view = view;
                    self.refresh(true);
                }
            }
            Previews { ids } if self.visible() => self.request_previews(ids),
            Probe { result } if self.demo => {
                if let Some(path) = std::env::var_os("BUFFER_TEST_REPORT") {
                    if let Ok(data) = serde_json::to_vec(&result) {
                        let _ = std::fs::write(path, data);
                    }
                }
            }
            _ => {}
        }
    }

    fn visible(&self) -> bool {
        (unsafe { IsWindowVisible(self.hwnd) }) != 0
    }

    fn show(&mut self) {
        if !self.web_ready {
            self.open_requested = true;
            return;
        }
        self.open_requested = false;
        unsafe {
            let foreground = GetForegroundWindow();
            if foreground != self.hwnd && IsChild(self.hwnd, foreground) == 0 {
                self.old_focus = foreground;
            }
            self.status = "";
            if !self.demo && !self.paused && self.sequence != GetClipboardSequenceNumber() {
                self.clip_retries = 0;
                self.capture();
            }
            self.view = View::All;
            self.query.clear();
            let mut monitor = self.position.map_or(null_mut(), |(x, y)| {
                MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL)
            });
            let saved = !monitor.is_null();
            if !saved {
                monitor = MonitorFromWindow(self.old_focus, MONITOR_DEFAULTTONEAREST);
            }
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..zeroed()
            };
            if GetMonitorInfoW(monitor, &mut info) != 0 {
                let (mut dpi, mut y_dpi) = (0, 0);
                if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut y_dpi) >= 0
                    && dpi != 0
                {
                    self.dpi = dpi;
                }
                let area = info.rcWork;
                let width = self.p(WIDTH);
                let height = self.p(HEIGHT);
                let gap = self.p(16);
                let (x, y) = if saved {
                    self.position.unwrap()
                } else {
                    (area.right - width - gap, area.bottom - height - gap)
                };
                self.place(
                    x.clamp(area.left, (area.right - width).max(area.left)),
                    y.clamp(area.top, (area.bottom - height).max(area.top)),
                );
            }
            self.open_since = Some(Instant::now());
            if let Some(web) = &self.web {
                web.visibility(true);
            }
            if self.demo && std::env::var_os("BUFFER_TEST_REPORT").is_some() {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            } else {
                ShowWindow(self.hwnd, SW_SHOW);
                activate(self.hwnd);
                if let Some(web) = &self.web {
                    web.focus();
                }
            }
            self.push(true, true);
            self.send_update();
        }
    }

    fn place(&self, x: i32, y: i32) {
        unsafe {
            let width = self.p(WIDTH);
            let height = self.p(HEIGHT);
            SetWindowPos(self.hwnd, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE);
            // Clip both the WebView and the top-level surface on systems without DWM rounding.
            let diameter = self.p(16);
            let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, diameter, diameter);
            if !region.is_null() && SetWindowRgn(self.hwnd, region, 1) == 0 {
                DeleteObject(region);
            }
        }
        if let Some(web) = &self.web {
            web.resize(self.hwnd);
        }
    }

    fn hide(&mut self, focus: bool) {
        self.pending = None;
        self.open_requested = false;
        self.open_since = None;
        self.requested_previews.clear();
        self.images.request(VecDeque::new());
        unsafe {
            KillTimer(self.hwnd, COPY_RETRY);
            let foreground = GetForegroundWindow();
            let active = foreground == self.hwnd || IsChild(self.hwnd, foreground) != 0;
            ShowWindow(self.hwnd, SW_HIDE);
            if let Some(web) = &self.web {
                web.visibility(false);
            }
            if focus && active && !self.old_focus.is_null() && IsWindow(self.old_focus) != 0 {
                activate(self.old_focus);
            }
        }
    }

    fn status(&self) -> &'static str {
        if !self.status.is_empty() {
            self.status
        } else if self.disk_error {
            "Ошибка хранилища"
        } else if self.paused {
            "Запись приостановлена"
        } else if !self.listen && !self.demo {
            "Буфер Windows недоступен"
        } else if self.hook.is_null() && self.fallback {
            "Ctrl+Alt+V  ·  открыть историю"
        } else {
            ""
        }
    }

    fn entry(&self, id: u64) -> Option<&Entry> {
        self.history.entries.iter().find(|e| e.id == id)
    }

    fn push(&self, reset: bool, open: bool) {
        if !self.web_ready || !self.visible() {
            return;
        }
        let mut rows: Vec<_> = self
            .history
            .matches(&self.query)
            .filter_map(|record| {
                let kind = match record.payload.category() {
                    Kind::Files => View::File,
                    Kind::Png | Kind::Dib | Kind::DibV5 => View::Image,
                    _ => View::Text,
                };
                let allowed = self.view == View::All
                    || self.view == kind
                    || (self.view == View::Queue && self.queue.contains(&record.id));
                allowed.then(|| Row {
                    id: record.id,
                    title: record.label.trim().chars().take(240).collect(),
                    time: record.timestamp,
                    pinned: record.pinned,
                    kind,
                })
            })
            .collect();
        if self.view == View::Queue {
            rows.sort_by_key(|row| self.queue.iter().position(|id| *id == row.id));
        }
        if let Some(web) = &self.web {
            web.send(
                "paint",
                &PanelState {
                    rows,
                    view: self.view,
                    queue: self.queue.len(),
                    reset,
                    open,
                    status: self.status(),
                    queue_key: self.queue_key,
                },
            );
        }
    }

    fn refresh(&self, reset: bool) {
        self.push(reset, false);
    }
    fn redraw(&self) {
        self.push(false, false);
    }

    fn send_settings(&self) {
        if let Some(web) = &self.web {
            web.send(
                "settings",
                &Settings {
                    win_v: self.win_v,
                    startup: autostarts(),
                    paused: self.paused,
                },
            );
        }
        self.send_update();
    }

    fn send_update(&self) {
        if self.web_ready && self.visible() {
            if let Some(web) = &self.web {
                web.send("update", &self.updater.interface());
            }
        }
    }

    fn change_setting(&mut self, setting: panel::Setting) {
        use panel::Setting::*;
        match setting {
            WinV if !self.demo => {
                let directory = store::directory();
                let flag = directory.join("keep-system-win-v");
                if self.win_v {
                    if std::fs::create_dir_all(directory)
                        .and_then(|_| std::fs::write(&flag, []))
                        .is_ok()
                    {
                        self.win_v = false;
                        if !self.hook.is_null() {
                            unsafe { UnhookWindowsHookEx(self.hook) };
                            self.hook = null_mut();
                        }
                        SWALLOW_V.with(|v| v.set(false));
                    } else {
                        self.status = "Не удалось изменить горячую клавишу";
                    }
                } else if std::fs::remove_file(flag).is_ok() {
                    self.win_v = true;
                    self.hook = enable_hook(self.hwnd);
                } else {
                    self.status = "Не удалось изменить горячую клавишу";
                }
                self.redraw();
            }
            Startup if !self.demo => {
                if !set_autostart(!autostarts()) {
                    self.status = "Не удалось изменить автозапуск";
                    self.redraw();
                }
            }
            Pause => {
                self.paused = !self.paused;
                self.sequence = unsafe { GetClipboardSequenceNumber() };
                self.redraw();
            }
            Clear => {
                self.history.clear_unpinned();
                self.prune_queue();
                self.persist();
                self.refresh(true);
            }
            Exit => unsafe {
                PostMessageW(self.hwnd, EXIT, 0, 0);
            },
            _ => {}
        }
        self.send_settings();
    }

    fn request_previews(&mut self, ids: Vec<u64>) {
        self.requested_previews = ids.into_iter().take(12).collect();
        let jobs = self
            .requested_previews
            .iter()
            .copied()
            .filter(|id| !self.images.contains(*id))
            .filter_map(|id| {
                let entry = self.entry(id)?;
                matches!(
                    entry.payload.category(),
                    Kind::Png | Kind::Dib | Kind::DibV5
                )
                .then(|| (id, Arc::clone(&entry.payload)))
            })
            .collect();
        self.images.request(jobs);
        self.send_images(self.requested_previews.iter().copied());
    }

    fn image_ready(&mut self) {
        let changed = self.images.collect(&self.requested_previews);
        if self.visible() {
            self.send_images(
                changed
                    .into_iter()
                    .filter(|id| self.requested_previews.contains(id)),
            );
        }
    }

    fn send_images(&self, ids: impl Iterator<Item = u64>) {
        let results: Vec<_> = ids
            .filter_map(|id| {
                self.images
                    .get(id)
                    .map(|preview| (id, preview.data.as_str()))
            })
            .collect();
        if !results.is_empty() {
            if let Some(web) = &self.web {
                web.send("previews", &results);
            }
        }
    }

    fn capture(&mut self) {
        unsafe {
            if self.paused || self.demo {
                KillTimer(self.hwnd, CLIP_RETRY);
                return;
            }
            let sequence = GetClipboardSequenceNumber();
            match self.formats.read(self.hwnd) {
                Ok(data) => {
                    self.sequence = sequence;
                    KillTimer(self.hwnd, CLIP_RETRY);
                    if let Some(payload) = data {
                        self.history.record(payload);
                        self.prune_queue();
                        self.persist();
                        if IsWindowVisible(self.hwnd) != 0 {
                            self.refresh(false);
                        }
                    }
                }
                Err(()) if self.clip_retries < 22 => {
                    self.clip_retries += 1;
                    SetTimer(self.hwnd, CLIP_RETRY, 75, None);
                }
                Err(()) => {
                    KillTimer(self.hwnd, CLIP_RETRY);
                }
            }
        }
    }

    fn persist(&self) {
        if let Some(writer) = &self.writer {
            writer.submit(&self.history);
        }
    }
    fn prune_queue(&mut self) {
        self.queue
            .retain(|id| self.history.entries.iter().any(|e| e.id == *id));
    }

    fn next(&mut self) {
        self.prune_queue();
        if let Some(&id) = self.queue.front() {
            self.start_copy(id, false, true);
        } else {
            self.show();
            self.view = View::Queue;
            self.refresh(true);
        }
    }

    fn start_copy(&mut self, id: u64, plain: bool, queue: bool) {
        self.pending = Some(Restore {
            id,
            plain,
            queue,
            attempts: 0,
        });
        self.restore();
    }

    fn restore(&mut self) {
        let Some(mut pending) = self.pending.take() else {
            return;
        };
        let ok = self.entry(pending.id).is_some_and(|entry| {
            if !self.demo {
                return self
                    .formats
                    .write(self.hwnd, &entry.payload, pending.plain)
                    .is_ok();
            }
            std::env::var_os("BUFFER_TEST_COPY")
                .is_none_or(|path| std::fs::write(path, &entry.label).is_ok())
        });
        if ok {
            if pending.queue && self.queue.front() == Some(&pending.id) {
                self.queue.pop_front();
            }
            self.status = "";
            self.hide(true);
        } else if pending.attempts < 16 && self.entry(pending.id).is_some() {
            pending.attempts += 1;
            self.pending = Some(pending);
            self.status = "Буфер занят. Повторяем…";
            unsafe {
                SetTimer(self.hwnd, COPY_RETRY, 65, None);
            }
            self.redraw();
        } else {
            unsafe {
                KillTimer(self.hwnd, COPY_RETRY);
            }
            self.status = "Не удалось скопировать. Попробуй ещё раз.";
            self.redraw();
        }
    }

    fn menu(&mut self, entry: Option<u64>, tray: bool, at: Option<POINT>) {
        unsafe {
            let menu = CreatePopupMenu();
            let item = |id: u16, label: &str, checked: bool| {
                AppendMenuW(
                    menu,
                    if checked { MF_CHECKED } else { MF_STRING },
                    id as usize,
                    wide(label).as_ptr(),
                );
            };
            let mut here = at.unwrap_or(POINT {
                x: self.p(WIDTH - 18),
                y: self.p(45),
            });
            if at.is_none() {
                ClientToScreen(self.hwnd, &mut here);
            }
            if tray {
                GetCursorPos(&mut here);
                activate(self.hwnd);
                item(1, "Открыть историю", false);
                if let Ok(c) = native_contracts::runtime::Catalog::current() {
                    if c.enabled("native.clip")
                        && c.resolve("native.srez", Some("srez.capture.open")).is_ok()
                    {
                        item(7, "Сделать снимок в Срезе", false);
                    }
                    if c.enabled("native.clip") && c.resolve("native.hub", None).is_ok() {
                        item(8, "Открыть Hub", false);
                    }
                }
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
            }
            if let Some(record) = entry.and_then(|id| self.entry(id)) {
                if record.payload.format(Kind::Text).is_some() {
                    item(20, "Скопировать без форматирования", false);
                }
                item(
                    21,
                    if record.pinned {
                        "Открепить"
                    } else {
                        "Закрепить"
                    },
                    false,
                );
                item(
                    22,
                    if self.queue.contains(&record.id) {
                        "Убрать из очереди"
                    } else {
                        "Добавить в очередь"
                    },
                    false,
                );
                item(23, "Удалить запись", false);
            } else {
                item(2, "Открывать по Win+V", self.win_v);
                item(3, "Запускать вместе с Windows", autostarts());
                item(4, "Приостановить запись", self.paused);
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
                item(5, "Очистить историю…", false);
                item(6, "Выход", false);
            }
            let action = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTALIGN,
                here.x,
                here.y,
                0,
                self.hwnd,
                null(),
            );
            DestroyMenu(menu);
            match action {
                1 => self.show(),
                2 => self.change_setting(panel::Setting::WinV),
                3 => self.change_setting(panel::Setting::Startup),
                4 => self.change_setting(panel::Setting::Pause),
                5 if MessageBoxW(
                    self.hwnd,
                    w!("Закреплённые записи останутся."),
                    w!("Очистить историю?"),
                    MB_ICONQUESTION | MB_YESNO,
                ) == IDYES =>
                {
                    self.change_setting(panel::Setting::Clear);
                }
                6 => self.change_setting(panel::Setting::Exit),
                7 | 8 => {
                    std::thread::spawn(move || {
                        use native_contracts::{
                            Action, CaptureMode,
                            runtime::{Catalog, request},
                        };
                        let op = if action == 7 {
                            Action::CaptureOpen {
                                mode: CaptureMode::Region,
                            }
                        } else {
                            Action::HubOpen {}
                        };
                        if let (Ok(c), Ok(req)) = (Catalog::current(), request("native.clip", op)) {
                            let _ = c.dispatch(&req);
                        }
                    });
                }
                20 => {
                    if let Some(id) = entry {
                        self.start_copy(id, true, false);
                    }
                }
                21 => {
                    if let Some(id) = entry {
                        if self.history.toggle_pin(id) {
                            self.persist();
                            self.redraw();
                        }
                    }
                }
                22 => {
                    if let Some(id) = entry {
                        if self.queue.contains(&id) {
                            self.queue.retain(|key| *key != id);
                        } else {
                            self.queue.push_back(id);
                        }
                        self.refresh(false);
                    }
                }
                23 => {
                    if let Some(id) = entry {
                        self.history.remove(id);
                        self.prune_queue();
                        self.persist();
                        self.refresh(false);
                    }
                }
                _ => {}
            }
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
        }
    }

    fn tray(&self, action: u32) {
        if self.demo || std::env::var_os("BUFFER_TEST_DIR").is_some() {
            return;
        }
        let mut data: NOTIFYICONDATAW = unsafe { zeroed() };
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = self.hwnd;
        data.uID = 1;
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = TRAY;
        data.hIcon = self.icon;
        let name = wide("Clip · История буфера");
        data.szTip[..name.len()].copy_from_slice(&name);
        unsafe {
            Shell_NotifyIconW(action, &data);
        }
    }

    fn notify_update(&self, version: &str) {
        if self.demo {
            return;
        }
        let mut data: NOTIFYICONDATAW = unsafe { zeroed() };
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = self.hwnd;
        data.uID = 1;
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_INFO | NIIF_RESPECT_QUIET_TIME;
        let title = wide(&format!("Доступен Clip {version}"));
        let body = wide("Открой Clip, чтобы установить обновление.");
        data.szInfoTitle[..title.len()].copy_from_slice(&title);
        data.szInfo[..body.len()].copy_from_slice(&body);
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    fn shutdown(&mut self) {
        self.tray(NIM_DELETE);
        self.writer.take();
        unsafe {
            if !self.hook.is_null() {
                UnhookWindowsHookEx(self.hook);
            }
            UnregisterHotKey(self.hwnd, OPEN_KEY);
            UnregisterHotKey(self.hwnd, NEXT_KEY);
            RemoveClipboardFormatListener(self.hwnd);
        }
    }
}

fn enable_hook(hwnd: HWND) -> HHOOK {
    HOOK_WINDOW.with(|v| v.set(hwnd));
    unsafe {
        SetWindowsHookExW(
            WH_KEYBOARD_LL,
            Some(win_v_hook),
            GetModuleHandleW(null()),
            0,
        )
    }
}

fn demo_text(text: &str) -> Format {
    Format {
        kind: Kind::Text,
        bytes: text
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect(),
    }
}

fn example_history() -> History {
    let mut list = History::default();
    if let Some(large) = std::env::var_os("BUFFER_STRESS_IMAGE").and_then(|p| std::fs::read(p).ok())
    {
        for i in 0..48 {
            list.record(Payload(if i % 2 == 0 {
                vec![demo_text(&format!("Тестовая запись {i}"))]
            } else {
                vec![
                    demo_text(&format!("Изображение {i}")),
                    Format {
                        kind: Kind::Png,
                        bytes: large.clone(),
                    },
                ]
            }));
        }
        return list;
    }
    let file = "C:\\Downloads\\Мои фотографии.zip";
    let mut drop = vec![20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0];
    drop.extend(file.encode_utf16().chain([0, 0]).flat_map(u16::to_le_bytes));
    list.record(Payload(vec![Format {
        kind: Kind::Files,
        bytes: drop,
    }]));
    list.record(Payload(vec![Format {
        kind: Kind::Png,
        bytes: include_bytes!("../../assets/buffer-64.png").to_vec(),
    }]));
    for label in [
        "Посмотреть вечером",
        "https://example.com/playlist",
        "Проверить настройки звука",
        "Забрать заказ после шести",
    ] {
        list.record(Payload(vec![demo_text(label)]));
    }
    list
}

unsafe extern "system" fn win_v_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let event = &*(lp as *const KBDLLHOOKSTRUCT);
            if event.vkCode == b'V' as u32 {
                let up = matches!(wp as u32, WM_KEYUP | WM_SYSKEYUP);
                let swallowed = SWALLOW_V.with(|state| state.get());
                if up && swallowed {
                    SWALLOW_V.with(|state| state.set(false));
                    return 1;
                }
                if !up
                    && (swallowed
                        || ((down(VK_LWIN) || down(VK_RWIN))
                            && !down(VK_CONTROL)
                            && !down(VK_SHIFT)
                            && !down(VK_MENU)))
                {
                    if !swallowed {
                        SWALLOW_V.with(|state| state.set(true));
                        // Keep Explorer from reading the released Win key as "open Start".
                        send_keys(&[input(0xe8, 0), input(0xe8, KEYEVENTF_KEYUP)]);
                        HOOK_WINDOW.with(|window| PostMessageW(window.get(), OPEN, 1, 0));
                    }
                    return 1;
                }
            }
        }
        CallNextHookEx(null_mut(), code, wp, lp)
    }
}

fn activate(window: HWND) -> bool {
    unsafe {
        if SetForegroundWindow(window) != 0 {
            return true;
        }
        let foreground = GetForegroundWindow();
        let other_thread = GetWindowThreadProcessId(foreground, null_mut());
        let this_thread = GetCurrentThreadId();
        if other_thread != 0
            && other_thread != this_thread
            && AttachThreadInput(this_thread, other_thread, 1) != 0
        {
            BringWindowToTop(window);
            SetForegroundWindow(window);
            AttachThreadInput(this_thread, other_thread, 0);
        }
        GetForegroundWindow() == window
    }
}

fn down(key: u16) -> bool {
    unsafe { GetAsyncKeyState(key.into()) < 0 }
}
fn input(key: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}
fn send_keys(input: &[INPUT]) -> bool {
    unsafe {
        SendInput(
            input.len() as u32,
            input.as_ptr(),
            size_of::<INPUT>() as i32,
        ) == input.len() as u32
    }
}

const RUN_KEY: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
fn autostarts() -> bool {
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            w!("Buffer"),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            &mut 0,
        ) == 0
    }
}
fn set_autostart(enable: bool) -> bool {
    unsafe {
        if !enable {
            return RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, w!("Buffer")) == 0;
        }
        let Ok(path) = std::env::current_exe() else {
            return false;
        };
        let command = wide(&format!("\"{}\" --background", path.display()));
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            w!("Buffer"),
            REG_SZ,
            command.as_ptr().cast(),
            (command.len() * 2) as u32,
        ) == 0
    }
}
