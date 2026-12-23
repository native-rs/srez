#![allow(unsafe_op_in_unsafe_fn)]
mod pins;
use self::pins::Pin;
mod hotkey;
mod views;

use crate::capture::{
    self, Color, Frame, LiveBlur, Mark, MarkGeometry, MarkHandle, Point, Rect, RegionHandle,
};
use crate::config::{Config, Hotkey, Mode, Quality};
use crate::export::{Clip, Format, Profile};
use crate::native::*;
use crate::palette::{self, Picker, Surface};
use crate::scroll::{Append, AutoProgress, ScrollStack, ScrollStep};
use crate::ui::{self, Action, EditorMenu, Tool};
use crate::updates;
use crate::video::{self, Event, Recording};
use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Controls::EM_SETLIMITTEXT;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const NATIVE_CAPTURE: u32 = WM_APP + 50;
const WINDOWS_SNIPPING_START: u32 = WM_APP + 51;
const START: u32 = WM_APP + 11;
const SETTINGS: u32 = WM_APP + 12;
const REMAP: u32 = WM_APP + 13;
const INPUT_OK: u32 = WM_APP + 14;
const INPUT_CANCEL: u32 = WM_APP + 15;
const PIN_LAST: u32 = WM_APP + 16;
const EXIT: u32 = WM_APP + 17;
// Type marker for the one ordinary window; the other SrezWindow HWNDs keep popup behavior.
const SETTINGS_FRAME: isize = 1;
const MAIN_HOTKEY: i32 = 100;
const PIN_HOTKEY: i32 = 101;
const SCROLL_TIMER: usize = 3;
const NOTICE_TIMER: usize = 4;
const NOTICE_MS: u32 = 4500;
const SCROLL_SETTLE_MS: u32 = 350;
const SCROLL_SAMPLE_MS: u32 = 160;

thread_local! {
    static STATE: RefCell<Option<App>> = const { RefCell::new(None) };
    // This UI thread has one Settings HWND. Unknown/high contrast stays on the
    // system focus cue. Consume the same contrast query already made for DWM,
    // instead of doing another accessibility query on every paint.
    static SETTINGS_DESIGN_FOCUS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

unsafe fn refresh_settings_chrome(hwnd: HWND) {
    let report = unsafe { native_window_chrome::apply_path_window_chrome(hwnd) };
    SETTINGS_DESIGN_FOCUS.with(|value| {
        value.set(report.is_ok_and(|r| r.contrast == native_window_chrome::Contrast::Standard));
    });
}

struct Selection {
    desk: Rect,
    panel_monitor: Rect,
    toolbar_position: Option<(Point, Rect)>,
    toolbar_drag: Option<Point>,
    pin_target: Option<isize>,
    scale: f32,
    shot: Frame,
    dim: Frame,
    drag_buffer: RefCell<Option<Dib>>,
    mode: Mode,
    target: Rect,
    anchor: Option<Point>,
    region_drag: Option<RegionDrag>,
    shape_drag: Option<ShapeDrag>,
    move_region: bool,
    previewing: bool,
    live_blur: Option<LiveBlur>,
    drag_monitor: Rect,
    pixels: Option<Frame>,
    edits: Vec<Mark>,
    rendered: Option<Frame>,
    drawing: Option<Mark>,
    drawing_origin: Point,
    tool: Tool,
    editor_menu: Option<EditorMenu>,
    tools: crate::markup::ToolPrefs,
    blur_selection: Option<usize>,
    slider_drag: Option<(Action, Tool, Rect)>,
    fps: u32,
    mic: bool,
    sound: bool,
    hover: Point,
}
#[derive(Clone, Copy)]
struct RegionDrag {
    region: Rect,
    pointer: Point,
    handle: RegionHandle,
}

#[derive(Clone, Copy)]
struct ShapeDrag {
    index: usize,
    geometry: MarkGeometry,
    pointer: Point,
    handle: MarkHandle,
}

enum EditHandle {
    Region(RegionHandle),
    Shape(usize, MarkGeometry, MarkHandle),
}

impl EditHandle {
    fn cursor(self) -> windows_sys::core::PCWSTR {
        match self {
            Self::Region(handle) => region_cursor(handle),
            Self::Shape(_, _, handle) => mark_cursor(handle),
        }
    }
}

impl Selection {
    fn editing(&self) -> bool {
        self.mode == Mode::Edit && self.pixels.is_some()
    }
    fn area_ready(&self) -> bool {
        let minimum = match self.mode {
            Mode::Video => (16, 16),
            Mode::Scroll => (32, 64),
            _ => return false,
        };
        self.target.w >= minimum.0
            && self.target.h >= minimum.1
            && self.anchor.is_none()
            && self.region_drag.is_none()
    }
    fn set_mode(&mut self, mode: Mode) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.editor_menu = None;
        self.target = Rect::default();
        self.pixels = None;
        self.rendered = None;
        self.edits.clear();
        self.drawing = None;
        self.live_blur = None;
        self.region_drag = None;
        self.shape_drag = None;
        self.move_region = true;
        self.blur_selection = None;
    }
    fn frame_bounds(&self) -> Rect {
        if self.mode == Mode::Video {
            self.drag_monitor
        } else {
            self.shot.bounds()
        }
    }

    fn region_handle(&self, p: Point, space: bool) -> Option<RegionHandle> {
        if self.pin_target.is_some()
            || self.anchor.is_some()
            || self.target.w < 2
            || self.target.h < 2
            || !(self.editing() || matches!(self.mode, Mode::Video | Mode::Scroll))
        {
            return None;
        }
        capture::crop_handle(self.target, p, ui::scale(self.scale, 7)).or_else(|| {
            (self.target.contains(p)
                && (matches!(self.mode, Mode::Video | Mode::Scroll) || self.move_region || space))
                .then_some(RegionHandle::Move)
        })
    }

    fn editable_shape(&self) -> Option<(usize, MarkGeometry)> {
        if !self.editing()
            || self.drawing.is_some()
            || self.region_drag.is_some()
            || self.move_region
        {
            return None;
        }
        capture::latest_editable_mark(&self.edits)
    }

    fn edit_handle(&self, p: Point, space: bool) -> Option<EditHandle> {
        if !space {
            if let Some((index, geometry)) = self.editable_shape() {
                let edge = ui::scale(self.scale, 5);
                if self.target.inset(-edge).contains(p) {
                    if let Some(handle) = self.project_geometry(geometry).hit(p, edge) {
                        return Some(EditHandle::Shape(index, geometry, handle));
                    }
                }
            }
        }
        self.region_handle(p, space).map(EditHandle::Region)
    }

    fn cancel_shape_drag(&mut self) -> bool {
        let Some(drag) = self.shape_drag.take() else {
            return false;
        };
        self.edits[drag.index].set_geometry(drag.geometry);
        self.render();
        true
    }

    fn commit_region(&mut self, original: Rect) {
        if self.editing() && original != self.target {
            for mark in &mut self.edits {
                mark.translate(original.x - self.target.x, original.y - self.target.y);
            }
            self.pixels = Some(self.shot.crop(self.target));
            self.render();
        }
    }

    fn begin_live_blur(&mut self, point: Point) {
        if let Some(frame) = &self.rendered {
            let mut blur = LiveBlur::new(frame);
            let preset = self.tools.get(Tool::BlurBrush);
            blur.segment(frame, point, point, preset.width, preset.strength);
            self.live_blur = Some(blur);
        }
    }

    fn render(&mut self) {
        let Some(mut out) = self.pixels.clone() else {
            return;
        };
        for mark in &self.edits {
            match mark {
                Mark::Text(at, text, color) => text_on(&mut out, *at, text, *color),
                Mark::Badge(at, number, color) => badge_on(&mut out, *at, *number, *color),
                _ => capture::paint_mark(&mut out, mark),
            }
        }
        self.rendered = Some(out);
    }
    fn edit_point(&self, p: Point) -> Point {
        let pixels = self
            .pixels
            .as_ref()
            .map(Frame::bounds)
            .unwrap_or(self.target);
        Point::new(
            (((p.x - self.target.x) as f64 * f64::from(pixels.w) / f64::from(self.target.w.max(1)))
                .round() as i32)
                .clamp(0, pixels.w.max(1) - 1),
            (((p.y - self.target.y) as f64 * f64::from(pixels.h) / f64::from(self.target.h.max(1)))
                .round() as i32)
                .clamp(0, pixels.h.max(1) - 1),
        )
    }

    fn image_scale(&self) -> (f32, f32) {
        self.pixels.as_ref().map_or((1., 1.), |pixels| {
            (
                self.target.w as f32 / pixels.w.max(1) as f32,
                self.target.h as f32 / pixels.h.max(1) as f32,
            )
        })
    }

    fn project_point(&self, p: Point) -> Point {
        let (sx, sy) = self.image_scale();
        Point::new(
            self.target.x + (p.x as f32 * sx).round() as i32,
            self.target.y + (p.y as f32 * sy).round() as i32,
        )
    }

    fn project_rect(&self, r: Rect) -> Rect {
        Rect::between(
            self.project_point(Point::new(r.x, r.y)),
            self.project_point(Point::new(r.right(), r.bottom())),
        )
    }

    fn project_geometry(&self, geometry: MarkGeometry) -> MarkGeometry {
        match geometry {
            MarkGeometry::Area(rect) => MarkGeometry::Area(self.project_rect(rect)),
            MarkGeometry::Segment(a, b) => {
                MarkGeometry::Segment(self.project_point(a), self.project_point(b))
            }
            MarkGeometry::Badge(at, radius) => MarkGeometry::Badge(
                self.project_point(at),
                (radius as f32 * self.image_scale().0).round().max(1.) as i32,
            ),
        }
    }

    fn options_tool(&self, menu: EditorMenu) -> Option<Tool> {
        match menu {
            EditorMenu::Tools(group) => Some(self.tools.last(group)),
            EditorMenu::Appearance => Some(self.tool),
            EditorMenu::More | EditorMenu::Video => None,
        }
    }
}
enum InputKind {
    Text(Point),
    Folder,
    Color(Tool),
}
struct Input {
    kind: InputKind,
    hwnd: HWND,
    edit: HWND,
    scale: f32,
    font: HFONT,
    palette: Option<ColorInput>,
}
struct ColorInput {
    picker: Picker,
    plane: Frame,
    hues: Frame,
    drag: Option<Surface>,
    invalid_hex: bool,
}
impl ColorInput {
    fn new(color: Color) -> Self {
        let picker = Picker::from_rgb(color);
        Self {
            plane: picker.plane(),
            hues: palette::hue_strip(),
            picker,
            drag: None,
            invalid_hex: false,
        }
    }

    fn change(&mut self, update: impl FnOnce(&mut Picker)) {
        let hue = self.picker.hue();
        update(&mut self.picker);
        if self.picker.hue() != hue {
            self.plane = self.picker.plane();
        }
        self.invalid_hex = false;
    }
}
impl Input {
    fn palette_region(&self, surface: Surface) -> Rect {
        let r = match surface {
            Surface::Plane => palette::PLANE,
            Surface::Hue => palette::HUE,
        };
        let s = |value| ui::scale(self.scale, value);
        Rect::new(s(r.x), s(r.y), s(r.w), s(r.h))
    }

    fn pick_color(&mut self, point: Point) {
        let Some(surface) = self.palette.as_ref().and_then(|view| view.drag) else {
            return;
        };
        let region = self.palette_region(surface);
        let palette = self.palette.as_mut().unwrap();
        palette.change(|picker| picker.pick(surface, region, point));
        unsafe {
            SetWindowTextW(self.edit, wide(palette.picker.hex()).as_ptr());
        }
    }

    fn hex_value(&self) -> Option<Color> {
        let mut text = [0; 8];
        let len = unsafe { GetWindowTextW(self.edit, text.as_mut_ptr(), text.len() as i32) };
        capture::parse_color(&String::from_utf16_lossy(&text[..len as usize]))
    }
}
struct Preview {
    record: Recording,
    format: Format,
    quality: Quality,
    clip: Clip,
    busy: bool,
    poster: Option<Frame>,
    poster_pending: bool,
    number: u64,
    trim_drag: Option<bool>,
    requested: Option<(f64, Instant)>,
    status: String,
}
impl Preview {
    fn profile(&self) -> Profile {
        Profile::new(
            self.format,
            self.quality,
            self.record.w,
            self.record.h,
            self.record.fps,
        )
    }
}
struct Rec {
    stop: Arc<AtomicBool>,
    started: Option<Instant>,
    stopping: bool,
    stop_pressed: bool,
    region: Rect,
}
struct ScrollCapture {
    region: Rect,
    source: HWND,
    frames: ScrollStack,
    drive: ScrollDrive,
    status: &'static str,
}

enum ScrollDrive {
    Auto(AutoProgress),
    Manual,
    Stopped,
}

struct App {
    service: HWND,
    overlay: HWND,
    settings: HWND,
    recorder: HWND,
    notice_win: HWND,
    notice_text: std::cell::RefCell<String>,
    recording_shades: [HWND; 4],
    preview_win: HWND,
    icon: HICON,
    update: updates::State,
    update_tx: Sender<updates::Event>,
    update_rx: Receiver<updates::Event>,
    announced_update: Option<String>,
    manual_update_check: bool,
    config: Config,
    config_path: PathBuf,
    cache: PathBuf,
    capture_hotkey: Option<Hotkey>,
    pin_hotkey: Option<Hotkey>,
    listen: Option<bool>,
    hook_ok: bool,
    integration_enabled: bool,
    settings_status: String,
    settings_section: crate::settings::Section,
    settings_focus: Option<crate::settings::Control>,
    clip_available: bool,
    snipping_status: crate::snipping::Status,
    selection: Option<Selection>,
    input: Option<Input>,
    record: Option<Rec>,
    scroll: Option<ScrollCapture>,
    preview: Option<Preview>,
    pins: HashMap<isize, Pin>,
    last: Option<Rc<Frame>>,
    last_region: Option<Rect>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    hover: Point,
    settings_scale: f32,
    bar_scale: f32,
    preview_scale: f32,
    generation: u64,
    exiting: bool,
}

pub fn run() {
    let external = std::env::args_os()
        .nth(1)
        .is_some_and(|s| s == "--native-capture");
    if std::env::current_exe().is_ok_and(|x| x.with_file_name("ffmpeg.exe").is_file()) {
        let _ = native_contracts::runtime::register_self("native.srez");
    }
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let lock = CreateMutexW(null(), 0, wide("Local\\Srez.Desktop.0").as_ptr());
        if !lock.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
            let previous = FindWindowW(wide("SrezWindow").as_ptr(), wide("SrezService").as_ptr());
            if !previous.is_null() {
                PostMessageW(
                    previous,
                    if external { NATIVE_CAPTURE } else { SETTINGS },
                    0,
                    0,
                );
            }
            CloseHandle(lock);
            return;
        }
        if !register_class() {
            message(null_mut(), "Не удалось создать класс окна Windows.");
            if !lock.is_null() {
                CloseHandle(lock);
            }
            return;
        }
        let hidden = Rect::new(0, 0, 2, 2);
        let service = make("SrezService", WS_EX_TOOLWINDOW, hidden);
        if service.is_null() {
            message(null_mut(), "Не удалось запустить «Срез».");
            if !lock.is_null() {
                CloseHandle(lock);
            }
            return;
        }
        let config_path = Config::path();
        let cache = config_path.with_file_name("MediaCache");
        let _ = std::fs::create_dir_all(&cache);
        expire_cache(cache.clone());
        let fresh = !config_path.exists();
        let mut config = Config::load(&config_path);
        config.autorun = startup_registered();
        if fresh {
            let _ = config.save(&config_path);
        }
        let (tx, rx) = mpsc::channel();
        let (update_tx, update_rx) = mpsc::channel();
        let error_path = config_path.with_file_name("update-error.txt");
        let update_error = std::fs::read_to_string(&error_path).unwrap_or_default();
        let _ = std::fs::remove_file(error_path);
        crate::integration::register();
        let mut app = App {
            service,
            overlay: make("Срез · Захват", WS_EX_TOOLWINDOW | WS_EX_TOPMOST, hidden),
            settings: make_settings(hidden),
            recorder: make(
                "Срез · Запись",
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                hidden,
            ),
            notice_win: make(
                "Срез · Сообщение",
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                hidden,
            ),
            notice_text: Default::default(),
            recording_shades: std::array::from_fn(|_| {
                make(
                    "Срез · Граница записи",
                    WS_EX_TOOLWINDOW
                        | WS_EX_TOPMOST
                        | WS_EX_NOACTIVATE
                        | WS_EX_LAYERED
                        | WS_EX_TRANSPARENT,
                    hidden,
                )
            }),
            preview_win: make("Срез · Видео", 0, hidden),
            icon: make_icon(1),
            update: updates::State::Idle,
            update_tx,
            update_rx,
            announced_update: None,
            manual_update_check: false,
            config,
            config_path,
            cache,
            capture_hotkey: None,
            pin_hotkey: None,
            listen: None,
            hook_ok: hotkey::start(service),
            integration_enabled: crate::integration::requested().unwrap_or(false),
            settings_status: update_error,
            settings_section: crate::settings::Section::default(),
            settings_focus: None,
            clip_available: false,
            snipping_status: crate::snipping::status(),
            selection: None,
            input: None,
            record: None,
            scroll: None,
            preview: None,
            pins: HashMap::new(),
            last: None,
            last_region: None,
            tx,
            rx,
            hover: Point::new(-1, -1),
            settings_scale: 1.0,
            bar_scale: 1.0,
            preview_scale: 1.0,
            generation: 0,
            exiting: false,
        };
        if let Err(err) = app.register_primary(app.config.capture_binding_for(app.integration_enabled)) {
            app.settings_status =
                format!("{err} Резервное сочетание — {}.", Hotkey::FALLBACK.label());
            let _ = app.register_primary(Hotkey::FALLBACK);
        }
        if let Err(err) = app.register_pin(app.config.pin) {
            app.settings_status = err;
        }
        app.sync_snipping_hook();
        app.check_update(false);
        SetTimer(service, 2, 6 * 60 * 60 * 1000, None);
        STATE.with(|slot| *slot.borrow_mut() = Some(app));
        if external {
            PostMessageW(service, NATIVE_CAPTURE, 0, 0);
        } else if fresh || std::env::args_os().any(|arg| arg == "--settings") {
            PostMessageW(service, SETTINGS, 0, 0);
        }
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let input = STATE.with(|s| {
                s.borrow()
                    .as_ref()
                    .and_then(|a| a.input.as_ref().map(|i| i.edit))
            });
            if input == Some(msg.hwnd)
                && msg.message == WM_KEYDOWN
                && [VK_RETURN, VK_ESCAPE].contains(&(msg.wParam as u16))
            {
                PostMessageW(
                    service,
                    if msg.wParam == VK_RETURN as usize {
                        INPUT_OK
                    } else {
                        INPUT_CANCEL
                    },
                    0,
                    0,
                );
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        STATE.with(|s| {
            s.borrow_mut().take();
        });
        if !lock.is_null() {
            CloseHandle(lock);
        }
    }
}

unsafe fn register_class() -> bool {
    let class = wide("SrezWindow");
    let instance = GetModuleHandleW(null());
    let mut icon = LoadIconW(instance, std::ptr::without_provenance::<u16>(1));
    if icon.is_null() {
        icon = LoadIconW(null_mut(), IDI_APPLICATION);
    }
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_DBLCLKS,
        lpfnWndProc: Some(wnd_proc),
        hInstance: instance,
        hIcon: icon,
        hIconSm: icon,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        lpszClassName: class.as_ptr(),
        ..zeroed()
    };
    RegisterClassExW(&wc) != 0
}
unsafe fn make(title: &str, ex: u32, r: Rect) -> HWND {
    make_window(title, ex, WS_POPUP | WS_CLIPCHILDREN, r, null())
}
unsafe fn make_settings(r: Rect) -> HWND {
    make_window(
        "Срез · Настройки",
        0,
        WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
        r,
        std::ptr::without_provenance(SETTINGS_FRAME as usize),
    )
}
unsafe fn make_window(
    title: &str,
    ex: u32,
    style: WINDOW_STYLE,
    r: Rect,
    kind: *const std::ffi::c_void,
) -> HWND {
    CreateWindowExW(
        ex,
        wide("SrezWindow").as_ptr(),
        wide(title).as_ptr(),
        style,
        r.x,
        r.y,
        r.w,
        r.h,
        null_mut(),
        null_mut(),
        GetModuleHandleW(null()),
        kind,
    )
}
unsafe fn make_icon(resource: usize) -> HICON {
    let image = LoadImageW(
        GetModuleHandleW(null()),
        std::ptr::without_provenance::<u16>(resource),
        IMAGE_ICON,
        GetSystemMetrics(SM_CXSMICON),
        GetSystemMetrics(SM_CYSMICON),
        0,
    );
    if image.is_null() {
        CopyIcon(LoadIconW(null_mut(), IDI_APPLICATION))
    } else {
        image.cast()
    }
}

fn refresh_core_theme() {
    use native_contracts::core::{self, Theme};
    match core::preferences("native.srez").theme {
        Theme::System => srez_ui::refresh_theme(),
        Theme::Light => srez_ui::set_dark_mode(false),
        Theme::Dark => srez_ui::set_dark_mode(true),
    }
    crate::settings::refresh_look();
}

fn startup_registered() -> bool {
    let subkey = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let name = wide("Srez");
    let mut bytes = 0;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            &mut bytes,
        )
    };
    status == ERROR_SUCCESS && bytes > 2
}

fn expire_cache(dir: PathBuf) {
    std::thread::spawn(move || {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let expired = entry
                .metadata()
                .ok()
                .and_then(|meta| meta.modified().ok())
                .and_then(|time| SystemTime::now().duration_since(time).ok())
                .is_some_and(|age| age > Duration::from_secs(7 * 86400));
            if expired
                && path
                    .file_name()
                    .and_then(|x| x.to_str())
                    .is_some_and(|x| x.starts_with("Srez-"))
            {
                let _ = std::fs::remove_file(path);
            }
        }
    });
}
fn fitting_scale(dpi: f32, work: Rect, w: i32, h: i32) -> f32 {
    dpi.min((work.w - 18).max(1) as f32 / w as f32)
        .min((work.h - 18).max(1) as f32 / h as f32)
}
fn client(hwnd: HWND) -> Rect {
    let mut r: RECT = unsafe { zeroed() };
    unsafe {
        GetClientRect(hwnd, &mut r);
    }
    rect(r)
}
fn invalidate(hwnd: HWND) {
    unsafe {
        InvalidateRect(hwnd, null(), 0);
    }
}
fn place(hwnd: HWND, r: Rect, top: bool) {
    unsafe {
        SetWindowPos(
            hwnd,
            if top { HWND_TOPMOST } else { HWND_TOP },
            r.x,
            r.y,
            r.w,
            r.h,
            SWP_SHOWWINDOW | SWP_NOACTIVATE,
        );
        InvalidateRect(hwnd, null(), 0);
    }
}
fn hide(hwnd: HWND) {
    unsafe {
        ShowWindow(hwnd, SW_HIDE);
    }
}
fn foreground(hwnd: HWND) {
    unsafe {
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE && l != 0
        && (*(l as *const CREATESTRUCTW)).lpCreateParams.addr() == SETTINGS_FRAME as usize
    {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, SETTINGS_FRAME);
    }
    if matches!(msg, WM_NCCALCSIZE | WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE)
        && GetWindowLongPtrW(hwnd, GWLP_USERDATA) == SETTINGS_FRAME
    {
        if msg == WM_NCCALCSIZE {
            // Paint our existing header across the client area; leave a maximized
            // window's work-area geometry to Windows, with no custom rounded region.
            if IsZoomed(hwnd) == 0 {
                return 0;
            }
        } else {
            refresh_settings_chrome(hwnd);
            invalidate(hwnd);
        }
    }
    if msg == WM_ERASEBKGND {
        return 1;
    }
    let result = STATE.with(|state| {
        let Ok(mut state) = state.try_borrow_mut() else {
            return None;
        };
        state.as_mut()?.event(hwnd, msg, w, l)
    });
    result.unwrap_or_else(|| DefWindowProcW(hwnd, msg, w, l))
}

impl App {
    fn event(&mut self, hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        if hwnd == self.service {
            if let Some(result) = crate::integration::handle(msg, w, l, |enabled| {
                self.reconcile_windows_binding(enabled)
            }) {
                return Some(result);
            }
            match msg {
                NATIVE_CAPTURE
                    if self.record.is_none()
                        && self.scroll.is_none()
                        && self.selection.is_none() =>
                {
                    self.show_capture();
                    if let Some(selected) = self.selection.as_mut() {
                        selected.mode = Mode::Shot;
                    }
                }
                WINDOWS_SNIPPING_START if hotkey::accepts_capture(l) => self.show_capture(),
                START => self.show_capture(),
                SETTINGS => self.show_settings(),
                PIN_LAST => self.pin_last(),
                EXIT => self.exit(),
                INPUT_OK => self.close_input(true),
                INPUT_CANCEL => self.close_input(false),
                WM_TIMER if w == 2 => self.check_update(false),
                WM_TIMER if w == SCROLL_TIMER => self.scroll_tick(),
                WM_TIMER if w == NOTICE_TIMER => self.hide_notice(),
                WM_TIMER => self.tick(),
                REMAP => self.accept_remap(Hotkey {
                    mods: (w >> 8) as u8,
                    key: w as u8,
                }),
                WM_HOTKEY if self.listen.is_some() => {}
                WM_HOTKEY if w == MAIN_HOTKEY as usize => self.show_capture(),
                WM_HOTKEY if w == PIN_HOTKEY as usize => self.pin_last(),
                _ => return None,
            }
            return Some(0);
        }

        match msg {
            WM_PAINT => {
                self.draw(hwnd);
                Some(0)
            }
            WM_COMMAND if (w >> 16) as u16 == EN_CHANGE as u16 => {
                if let Some(input) = self.input.as_mut().filter(|input| {
                    input.hwnd == hwnd && input.edit as LPARAM == l && input.palette.is_some()
                }) {
                    if let Some(color) = input.hex_value() {
                        input
                            .palette
                            .as_mut()
                            .unwrap()
                            .change(|picker| picker.set_rgb(color));
                    }
                    invalidate(hwnd);
                    return Some(0);
                }
                None
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                self.press(hwnd, point_from(l));
                Some(0)
            }
            WM_LBUTTONUP => {
                self.release(hwnd, point_from(l));
                Some(0)
            }
            WM_MOUSEMOVE => {
                let pt = point_from(l);
                self.motion(hwnd, pt);
                if hwnd == self.overlay {
                    self.overlay_cursor(pt);
                }
                Some(0)
            }
            WM_SETCURSOR if hwnd == self.overlay && (l as u16) == HTCLIENT as u16 => {
                let mut pt: POINT = unsafe { zeroed() };
                let p = cursor();
                pt.x = p.x;
                pt.y = p.y;
                unsafe {
                    ScreenToClient(hwnd, &mut pt);
                }
                self.overlay_cursor(Point::new(pt.x, pt.y));
                Some(1)
            }
            WM_SETFOCUS | WM_KILLFOCUS if hwnd == self.settings => {
                invalidate(hwnd);
                None
            }
            WM_KEYDOWN if hwnd == self.settings && self.settings_key(w as u16, l) => Some(0),
            WM_KEYDOWN | WM_SYSKEYDOWN if self.key(hwnd, w as u16) => Some(0),
            WM_NCHITTEST if self.recording_shades.contains(&hwnd) => Some(HTTRANSPARENT as LRESULT),
            WM_NCHITTEST
                if hwnd == self.settings
                    || hwnd == self.preview_win
                    || self.input.as_ref().is_some_and(|i| i.hwnd == hwnd) =>
            {
                let mut p: POINT = unsafe { zeroed() };
                let global = point_from(l);
                p.x = global.x;
                p.y = global.y;
                unsafe {
                    ScreenToClient(hwnd, &mut p);
                }
                let s = if hwnd == self.settings {
                    self.settings_scale
                } else if hwnd == self.preview_win {
                    self.preview_scale
                } else {
                    self.input.as_ref().map_or(1.0, |i| i.scale)
                };
                let area = client(hwnd);
                let local = Point::new(p.x, p.y);
                let control = if hwnd == self.settings {
                    self.settings_action(local, area).is_some()
                } else if hwnd == self.preview_win {
                    ui::hit(&self.preview_layout().0, local).is_some()
                } else {
                    false
                };
                let top = if hwnd == self.settings { 44 } else { 57 };
                if p.x >= 0 && p.x < area.w && p.y >= 0 && p.y < ui::scale(s, top) && !control {
                    Some(HTCAPTION as isize)
                } else if hwnd == self.settings && area.contains(local) {
                    // Its header actions are our client controls, not system caption buttons.
                    Some(HTCLIENT as isize)
                } else {
                    None
                }
            }
            WM_CLOSE => {
                if hwnd == self.overlay {
                    self.close_capture();
                } else if hwnd == self.recorder {
                    if self.scroll.is_some() {
                        self.cancel_scroll();
                    } else {
                        self.stop_recording();
                    }
                } else if hwnd == self.settings {
                    self.cancel_remap();
                    hide(hwnd);
                } else if self.input.as_ref().is_some_and(|i| i.hwnd == hwnd) {
                    self.close_input(false);
                } else if self.pins.remove(&(hwnd as isize)).is_some() {
                    unsafe {
                        DestroyWindow(hwnd);
                    }
                } else {
                    hide(hwnd);
                }
                Some(0)
            }
            WM_MOUSEWHEEL if self.pins.contains_key(&(hwnd as isize)) => {
                let global = point_from(l);
                let r = window_area(hwnd);
                self.pin_zoom(
                    hwnd,
                    ((w >> 16) as i16) > 0,
                    Some(Point::new(global.x - r.x, global.y - r.y)),
                );
                Some(0)
            }
            WM_RBUTTONUP if hwnd == self.overlay => {
                self.capture_menu();
                Some(0)
            }
            WM_RBUTTONUP if self.pins.contains_key(&(hwnd as isize)) => {
                self.copy_pin(hwnd);
                Some(0)
            }
            WM_CAPTURECHANGED if hwnd == self.overlay => {
                if let Some(sel) = self.selection.as_mut() {
                    sel.drawing = None;
                    sel.live_blur = None;
                    if let Some(drag) = sel.region_drag.take() {
                        sel.target = drag.region;
                    }
                    sel.cancel_shape_drag();
                    sel.anchor = None;
                    sel.drag_buffer.get_mut().take();
                    sel.slider_drag = None;
                    sel.toolbar_drag = None;
                    invalidate(hwnd);
                }
                Some(0)
            }
            WM_CAPTURECHANGED if hwnd == self.recorder => {
                if let Some(record) = &mut self.record {
                    record.stop_pressed = false;
                }
                Some(0)
            }
            WM_CAPTURECHANGED if self.pins.contains_key(&(hwnd as isize)) => {
                if let Some(pin) = self.pins.get_mut(&(hwnd as isize)) {
                    pin.drag = None;
                }
                Some(0)
            }
            WM_CAPTURECHANGED if self.input.as_ref().is_some_and(|input| input.hwnd == hwnd) => {
                if let Some(palette) = self.input.as_mut().and_then(|input| input.palette.as_mut())
                {
                    palette.drag = None;
                }
                Some(0)
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE if hwnd == self.settings => {
                refresh_core_theme();
                invalidate(hwnd);
                Some(0)
            }
            WM_DISPLAYCHANGE if hwnd == self.overlay && self.selection.is_some() => {
                self.close_capture();
                Some(0)
            }
            WM_DISPLAYCHANGE if hwnd == self.recorder && self.record.is_some() => {
                self.stop_recording();
                Some(0)
            }
            WM_QUERYENDSESSION => {
                self.stop_recording();
                Some(1)
            }
            _ => None,
        }
    }

    fn register_primary(&mut self, key: Hotkey) -> Result<(), String> {
        if !key.allowed() {
            return Err("Выбери сочетание с буквой, цифрой или функциональной клавишей.".into());
        }
        if key == Hotkey::CAPTURE && !(self.config.take_snipping_shortcut && self.integration_enabled) {
            return Err("Сочетание Win + Shift + S сейчас у штатных «Ножниц».".into());
        }
        if self.pin_hotkey == Some(key) {
            return Err("Это сочетание уже закреплено за другим действием.".into());
        }
        if self.capture_hotkey == Some(key) {
            return Ok(());
        }
        let old = self.capture_hotkey.take();
        self.unregister_primary(old);
        let register = |this: &Self, key: Hotkey| -> bool {
            if key == Hotkey::CAPTURE {
                this.hook_ok && this.config.take_snipping_shortcut && this.integration_enabled
            } else {
                unsafe {
                    RegisterHotKey(
                        this.service,
                        MAIN_HOTKEY,
                        u32::from(key.mods) | MOD_NOREPEAT,
                        u32::from(key.key),
                    ) != 0
                }
            }
        };
        if register(self, key) {
            self.capture_hotkey = Some(key);
            Ok(())
        } else {
            if let Some(old) = old.filter(|old| register(self, *old)) {
                self.capture_hotkey = Some(old);
            }
            Err(format!("Сочетание {} занято или недоступно.", key.label()))
        }
    }

    fn unregister_primary(&self, old: Option<Hotkey>) {
        if old.is_some() && old != Some(Hotkey::CAPTURE) {
            unsafe {
                UnregisterHotKey(self.service, MAIN_HOTKEY);
            }
        }
    }
    fn register_pin(&mut self, key: Option<Hotkey>) -> Result<(), String> {
        if let Some(key) = key {
            if !key.allowed() || key == Hotkey::CAPTURE || Some(key) == self.capture_hotkey {
                return Err("Выбери другое сочетание для закрепления.".into());
            }
        }
        if key == self.pin_hotkey {
            return Ok(());
        }
        let old = self.pin_hotkey.take();
        unsafe {
            UnregisterHotKey(self.service, PIN_HOTKEY);
        }
        let register = |key: Hotkey| unsafe {
            RegisterHotKey(
                self.service,
                PIN_HOTKEY,
                u32::from(key.mods) | MOD_NOREPEAT,
                u32::from(key.key),
            ) != 0
        };
        if let Some(key) = key.filter(|k| !register(*k)) {
            self.pin_hotkey = old.filter(|key| register(*key));
            return Err(format!("Сочетание {} занято или недоступно.", key.label()));
        }
        self.pin_hotkey = key;
        Ok(())
    }
    fn accept_remap(&mut self, key: Hotkey) {
        let Some(pin) = self.listen.take() else {
            return;
        };
        hotkey::listen(false);
        let result = if pin {
            self.register_pin(Some(key))
        } else {
            self.register_primary(key)
        };
        self.settings_status = match result {
            Err(err) => err,
            Ok(()) => {
                if pin {
                    self.config.pin = Some(key);
                } else {
                    self.config.capture = key;
                }
                self.persist();
                "Сочетание сохранено".into()
            }
        };
        invalidate(self.settings);
    }
    fn cancel_remap(&mut self) {
        if self.listen.take().is_some() {
            hotkey::listen(false);
            self.settings_status.clear();
        }
    }
    /// Srez keeps no icon in the notification area, so it shows its messages itself:
    /// a line in the corner of the screen the pointer is on, gone after a few seconds or a click.
    fn notice(&self, text: &str) {
        let (monitor, _, work) = monitor(cursor());
        let scale = monitor_scale(monitor);
        let s = |x| ui::scale(scale, x);
        let width = (text_width(text, s(13)) + s(32)).min(work.w - s(32));
        let area = Rect::new(
            work.right() - width - s(16),
            work.bottom() - s(44) - s(16),
            width,
            s(44),
        );
        *self.notice_text.borrow_mut() = text.to_owned();
        unsafe {
            let corners = CreateRoundRectRgn(0, 0, area.w + 1, area.h + 1, s(16), s(16));
            if SetWindowRgn(self.notice_win, corners, 1) == 0 {
                DeleteObject(corners);
            }
            SetTimer(self.service, NOTICE_TIMER, NOTICE_MS, None);
        }
        place(self.notice_win, area, true);
    }
    fn hide_notice(&self) {
        unsafe { KillTimer(self.service, NOTICE_TIMER) };
        hide(self.notice_win);
    }

    fn show_settings(&mut self) {
        refresh_core_theme();
        self.snipping_status = crate::snipping::status();
        let (monitor, _, work) = monitor(cursor());
        self.clip_available = native_contracts::runtime::Catalog::current()
            .is_ok_and(|c| c.can_signal("native.srez","native.clip","clip.history.open"));
        use crate::settings::{HEIGHT, WIDTH};
        self.settings_scale = fitting_scale(monitor_scale(monitor), work, WIDTH, HEIGHT);
        let s = |x| ui::scale(self.settings_scale, x);
        let r = center(work, s(WIDTH), s(HEIGHT));
        self.hover = Point::new(-1, -1);
        self.settings_focus = None;
        unsafe {
            refresh_settings_chrome(self.settings);
        }
        place(self.settings, r, false);
        foreground(self.settings);
    }

    fn show_capture(&mut self) {
        refresh_core_theme();
        if self.scroll.is_some() {
            self.finish_scroll("Снимок скопирован.");
            return;
        }
        if self.record.is_some() {
            self.stop_recording();
            return;
        }
        if self.selection.is_some() {
            self.close_capture();
            return;
        }
        self.cancel_remap();
        let desk = desktop();
        let p = cursor();
        let (handle, screen, _) = monitor(p);
        let Some(shot) = grab(desk) else {
            self.notice("Не удалось получить снимок экрана.");
            return;
        };
        let scale = monitor_scale(handle).min(screen.w as f32 / 608.0);
        let dim = shot.darken();
        let mode = self.config.startup_mode();
        let mut tools = self.config.tools.clone();
        tools.migrate(self.config.mark_color, self.config.stroke_width, self.config.highlight_width,
            self.config.blur_width, self.config.blur_strength);
        self.selection = Some(Selection {
            desk,
            panel_monitor: screen.offset(-desk.x, -desk.y),
            toolbar_position: None,
            toolbar_drag: None,
            pin_target: None,
            scale,
            shot,
            dim,
            drag_buffer: RefCell::new(None),
            mode,
            target: Rect::default(),
            anchor: None,
            region_drag: None,
            shape_drag: None,
            move_region: true,
            previewing: false,
            live_blur: None,
            drag_monitor: Rect::default(),
            pixels: None,
            edits: Vec::new(),
            rendered: None,
            drawing: None,
            drawing_origin: Point::default(),
            tool: Tool::Pen,
            editor_menu: None,
            tools,
            blur_selection: None,
            slider_drag: None,
            fps: self.config.fps,
            mic: self.config.mic,
            sound: self.config.sound,
            hover: p.offset_for(desk),
        });
        place(self.overlay, desk, true);
        foreground(self.overlay);
        self.overlay_cursor(p.offset_for(desk));
    }

    fn overlay_cursor(&self, p: Point) {
        let Some(selection) = self.selection.as_ref() else {
            return;
        };
        let (panel, buttons) = self.overlay_layout(selection);
        let (_, bounds, sf) = self.overlay_position(selection);
        let in_menu = Self::editor_popover(selection, panel, bounds, sf)
            .is_some_and(|(area, _)| area.contains(p));
        let icon = if let Some(drag) = selection.shape_drag {
            mark_cursor(drag.handle)
        } else if let Some(drag) = selection.region_drag {
            region_cursor(drag.handle)
        } else if selection.toolbar_drag.is_some()
            || (selection.drawing.is_none() && ui::hit(&buttons, p) == Some(Action::MovePanel))
        {
            IDC_SIZEALL
        } else if selection.drawing.is_none() {
            if panel.contains(p) || in_menu
                || Self::mode_bar(selection, panel, bounds, sf).is_some_and(|bar| bar.contains(p))
            {
                IDC_ARROW
            } else {
                selection
                    .edit_handle(p, unsafe { GetKeyState(VK_SPACE as i32) < 0 })
                    .map_or(IDC_CROSS, EditHandle::cursor)
            }
        } else {
            IDC_CROSS
        };
        unsafe {
            SetCursor(LoadCursorW(null_mut(), icon));
        }
    }

    fn close_capture(&mut self) {
        if self
            .input
            .as_ref()
            .is_some_and(|i| matches!(i.kind, InputKind::Text(_) | InputKind::Color(_)))
        {
            self.close_input(false);
        }
        let edited_pin = self.selection.take().and_then(|sel| sel.pin_target);
        unsafe {
            ReleaseCapture();
        }
        hide(self.overlay);
        if let Some(id) = edited_pin.filter(|id| self.pins.contains_key(id)) {
            let window = id as HWND;
            place(window, window_area(window), true);
        }
    }

    fn set_mode(&mut self, mode: Mode) {
        if let Some(selection) = self.selection.as_mut() {
            let target = selection.target;
            let preserve = selection.editing() || selection.area_ready();
            if selection.mode != mode {
                selection.set_mode(mode);
                if preserve {
                    selection.target = target.intersect(selection.frame_bounds());
                    if mode == Mode::Edit {
                        selection.pixels = Some(selection.shot.crop(selection.target));
                        selection.render();
                    }
                }
            }
        }
        self.config.last_mode = mode;
        self.persist();
        invalidate(self.overlay);
    }

    fn persist(&mut self) {
        if let Err(e) = self.config.save(&self.config_path) {
            self.notice(&format!("Не удалось сохранить настройки. {e}"));
        }
    }
}
trait LocalPoint {
    fn offset_for(self, r: Rect) -> Point;
}
impl LocalPoint for Point {
    fn offset_for(self, r: Rect) -> Point {
        Point::new(self.x - r.x, self.y - r.y)
    }
}

impl App {
    fn press(&mut self, hwnd: HWND, p: Point) {
        if hwnd == self.notice_win {
            self.hide_notice();
            return;
        }
        if hwnd == self.overlay {
            if self
                .input
                .as_ref()
                .is_some_and(|input| input.palette.is_some())
            {
                self.close_input(false);
                return;
            }
            let Some(selection) = self.selection.as_ref() else {
                return;
            };
            let (panel, buttons) = self.overlay_layout(selection);
            let (_, bounds, sf) = self.overlay_position(selection);
            let in_menu = Self::editor_popover(selection, panel, bounds, sf)
                .is_some_and(|(area, _)| area.contains(p));
            if let Some(action) = ui::hit(&buttons, p) {
                if !matches!(
                    action,
                    Action::EditorMenu(_)
                        | Action::ToolOption(_)
                        | Action::CustomColor
                        | Action::StrokeWidth
                        | Action::BlurStrength
                        | Action::Color(_)
                ) && self
                    .selection
                    .as_mut()
                    .unwrap()
                    .editor_menu
                    .take()
                    .is_some()
                {
                    invalidate(hwnd);
                }
                if action == Action::MovePanel {
                    let selection = self.selection.as_mut().unwrap();
                    selection.toolbar_drag = Some(Point::new(p.x - panel.x, p.y - panel.y));
                    unsafe {
                        SetCapture(hwnd);
                    }
                } else {
                    self.act(action, p);
                }
                return;
            }
            if selection.previewing || in_menu
                || Self::mode_bar(selection, panel, bounds, sf).is_some_and(|bar| bar.contains(p))
            {
                return;
            }
            if panel.contains(p) {
                if selection.editor_menu.is_some() {
                    self.selection.as_mut().unwrap().editor_menu = None;
                    invalidate(hwnd);
                    return;
                }
                self.selection.as_mut().unwrap().toolbar_drag =
                    Some(Point::new(p.x - panel.x, p.y - panel.y));
                unsafe { SetCapture(hwnd); }
                return;
            }
            let selection = self.selection.as_mut().unwrap();
            if selection.editor_menu.take().is_some() {
                invalidate(hwnd);
                return;
            }
            let space = unsafe { GetKeyState(VK_SPACE as i32) < 0 };
            if let Some(hit) = selection.edit_handle(p, space) {
                match hit {
                    EditHandle::Region(handle) => {
                        selection.region_drag = Some(RegionDrag {
                            region: selection.target,
                            pointer: p,
                            handle,
                        });
                        invalidate(hwnd);
                    }
                    EditHandle::Shape(index, geometry, handle) => {
                        selection.shape_drag = Some(ShapeDrag {
                            index,
                            geometry,
                            pointer: p,
                            handle,
                        });
                    }
                }
                unsafe { SetCapture(hwnd) };
                return;
            }
            if selection.editing() {
                if !selection.target.contains(p) {
                    return;
                }
                let local = selection.edit_point(p);
                if selection.tool == Tool::Text {
                    self.open_input(InputKind::Text(local));
                    invalidate(hwnd);
                    return;
                }
                if selection.tool == Tool::Blur {
                    selection.blur_selection = None;
                }
                selection.drawing_origin = local;
                let preset = selection.tools.get(selection.tool);
                let color = preset.color;
                let area = Rect::new(local.x, local.y, 0, 0);
                selection.drawing = Some(match selection.tool {
                    Tool::Pen => Mark::Pen(vec![local], color, preset.width),
                    Tool::Highlight => {
                        Mark::Highlight(vec![local], color, preset.width)
                    }
                    Tool::Line => Mark::Line(local, local, color, preset.width),
                    Tool::Arrow => Mark::Arrow(local, local, color, preset.width),
                    Tool::Box => Mark::Box(area, color, preset.width),
                    Tool::Ellipse => Mark::Ellipse(area, color, preset.width),
                    Tool::Badge => {
                        let number = selection
                            .edits
                            .iter()
                            .filter(|mark| matches!(mark, Mark::Badge(..)))
                            .count() as u32
                            + 1;
                        Mark::Badge(local, number, color)
                    }
                    Tool::Blur => Mark::Blur(area, preset.strength),
                    Tool::BlurBrush => {
                        selection.begin_live_blur(local);
                        Mark::BlurBrush(vec![local], preset.width, preset.strength)
                    }
                    Tool::Mask => Mark::Mask(area),
                    Tool::Text => return,
                });
            } else {
                let fresh = selection.target.w == 0 && selection.target.h == 0;
                selection.anchor = Some(p);
                selection.target = Rect::new(p.x, p.y, 0, 0);
                let (_, screen, _) =
                    monitor(Point::new(p.x + selection.desk.x, p.y + selection.desk.y));
                selection.drag_monitor = screen.offset(-selection.desk.x, -selection.desk.y);
                // The initial desktop is already dimmed. A point has no border yet.
                if fresh {
                    unsafe { SetCapture(hwnd) };
                    return;
                }
            }
            unsafe {
                SetCapture(hwnd);
            }
            invalidate(hwnd);
        } else if hwnd == self.settings {
            self.settings_focus = None;
            if let Some(control) = self.settings_action(p, client(hwnd)) {
                self.activate_setting(control, p);
            }
            invalidate(hwnd);
        } else if hwnd == self.recorder {
            if let Some(action) = ui::hit(&self.record_layout(), p) {
                if action == Action::Stop {
                    if let Some(record) = &mut self.record {
                        record.stop_pressed = true;
                        unsafe { SetCapture(hwnd) };
                    }
                } else {
                    self.act(action, p);
                }
            }
        } else if hwnd == self.preview_win {
            let (buttons, bar) = self.preview_layout();
            if let Some(action) = ui::hit(&buttons, p) {
                self.act(action, p);
            } else if bar.contains(p) {
                if let Some(preview) = self.preview.as_mut().filter(|v| !v.busy) {
                    let t = timeline_at(bar, p) * preview.record.elapsed;
                    preview.trim_drag =
                        Some((preview.clip.to - t).abs() < (preview.clip.from - t).abs());
                    unsafe {
                        SetCapture(hwnd);
                    }
                    self.trim(p);
                }
            }
        } else if self.input.as_ref().is_some_and(|i| i.hwnd == hwnd) {
            if let Some(action) = ui::hit(&self.input_layout(), p) {
                self.act(action, p);
                return;
            }
            if let Some((input, surface)) = self
                .input
                .as_mut()
                .filter(|i| i.palette.is_some())
                .and_then(|input| {
                    let surface = [Surface::Plane, Surface::Hue]
                        .into_iter()
                        .find(|&surface| input.palette_region(surface).contains(p))?;
                    Some((input, surface))
                })
            {
                input.palette.as_mut().unwrap().drag = Some(surface);
                unsafe { SetCapture(hwnd) };
                input.pick_color(p);
                invalidate(hwnd);
            }
        } else if self.pins.contains_key(&(hwnd as isize)) {
            self.pin_press(hwnd, p);
        }
    }

    fn motion(&mut self, hwnd: HWND, p: Point) {
        if let Some(input) = self.input.as_mut().filter(|input| {
            input.hwnd == hwnd
                && input
                    .palette
                    .as_ref()
                    .is_some_and(|view| view.drag.is_some())
        }) {
            input.pick_color(p);
            invalidate(hwnd);
            return;
        }
        if self.pins.contains_key(&(hwnd as isize)) {
            self.pin_motion(hwnd, p);
            return;
        }
        if hwnd == self.overlay {
            let Some(sel) = self.selection.as_ref() else {
                return;
            };
            let (panel, bounds, sf) = self.overlay_position(sel);
            let popover = Self::editor_popover(sel, panel, bounds, sf).map(|(area, _)| area);
            let mode_bar = Self::mode_bar(sel, panel, bounds, sf);
            let slider = sel.slider_drag;
            let sel = self.selection.as_mut().unwrap();
            let was = sel.hover;
            let old = sel.target;
            sel.hover = p;
            if let Some(drag) = sel.shape_drag {
                let (sx, sy) = sel.image_scale();
                let geometry = drag.geometry.adjusted(
                    drag.handle,
                    ((p.x - drag.pointer.x) as f32 / sx).round() as i32,
                    ((p.y - drag.pointer.y) as f32 / sy).round() as i32,
                    sel.pixels.as_ref().unwrap().bounds(),
                );
                if sel.edits[drag.index].geometry() != Some(geometry) {
                    sel.edits[drag.index].set_geometry(geometry);
                    sel.render();
                    invalidate_area(hwnd, sel.target.inset(-ui::scale(sel.scale, 12)));
                }
                return;
            }
            if let Some(drag) = sel.region_drag {
                sel.target = capture::adjust_region(
                    drag.region,
                    drag.handle,
                    p.x - drag.pointer.x,
                    p.y - drag.pointer.y,
                    sel.frame_bounds(),
                );
                if old != sel.target {
                    crate::selection::damage(
                        old, sel.target, sel.shot.bounds(), sel.scale, true,
                        |r| invalidate_area(hwnd, r),
                    );
                    let current = self.selection.as_ref().unwrap();
                    let (new_panel, screen, scale) = self.overlay_position(current);
                    let new_bar = Self::mode_bar(current, new_panel, screen, scale);
                    // Never join bars on opposite sides of the desktop into a single rectangle.
                    for (before, after) in [(Some(panel), Some(new_panel)), (mode_bar, new_bar)] {
                        if before != after || sf != scale
                            || before.is_some_and(|bar| bar.contains(was) || bar.contains(p))
                        {
                            for (bar, factor) in [(before, sf), (after, scale)] {
                                if let Some(r) = bar {
                                    invalidate_area(hwnd, r.inset(-ui::scale(factor, 40)));
                                }
                            }
                        }
                    }
                }
                return;
            }
            if let Some(offset) = sel.toolbar_drag {
                let (_, screen, _) = monitor(Point::new(p.x + sel.desk.x, p.y + sel.desk.y));
                sel.toolbar_position = Some((
                    Point::new(p.x - offset.x, p.y - offset.y),
                    screen.offset(-sel.desk.x, -sel.desk.y),
                ));
                let current = self.selection.as_ref().unwrap();
                let (new, screen, scale) = self.overlay_position(current);
                for bar in [mode_bar, Self::mode_bar(current, new, screen, scale)].into_iter().flatten() {
                    invalidate_area(hwnd, bar.inset(-ui::scale(scale, 40)));
                }
                invalidate_area(hwnd, cover(panel, new).inset(-ui::scale(sf, 39)));
                return;
            }
            if let Some((action, tool, track)) = slider {
                set_edit_param(sel, action, tool, track, p);
                invalidate(hwnd);
                return;
            }
            if let Some(anchor) = sel.anchor {
                let viewport = sel.frame_bounds();
                sel.target = Rect::between(anchor, p).intersect(viewport);
                crate::selection::damage(
                    old, sel.target, sel.shot.bounds(), sel.scale, false,
                    |r| invalidate_area(hwnd, r),
                );
                if panel.contains(was) || panel.contains(p) {
                    invalidate_area(hwnd, panel.inset(-ui::scale(sf, 40)));
                }
            } else {
                let local = sel.pixels.as_ref().map(|_| sel.edit_point(p));
                if let (Some(mark), Some(point)) = (sel.drawing.as_mut(), local) {
                    let previous = match mark {
                        Mark::BlurBrush(points, width, _) | Mark::Highlight(points, _, width) => {
                            points.last().map(|&last| (last, *width))
                        }
                        _ => None,
                    };
                    let before = if previous.is_some() {
                        Rect::default()
                    } else {
                        mark_bounds(mark)
                    };
                    match mark {
                        Mark::BlurBrush(points, width, radius) => {
                            if let Some(&previous) =
                                points.last().filter(|&&previous| previous != point)
                            {
                                if let (Some(blur), Some(base)) =
                                    (&mut sel.live_blur, &sel.rendered)
                                {
                                    blur.segment(base, previous, point, *width, *radius);
                                }
                                points.push(point);
                            }
                        }
                        Mark::Pen(points, _, _) | Mark::Highlight(points, _, _) => {
                            if points.last() != Some(&point) {
                                points.push(point);
                            }
                        }
                        Mark::Line(start, end, ..) | Mark::Arrow(start, end, ..) => {
                            *end = if unsafe { GetKeyState(VK_SHIFT as i32) < 0 } {
                                capture::snapped_segment(*start, point)
                            } else {
                                point
                            };
                        }
                        Mark::Box(area, ..) | Mark::Ellipse(area, ..) => {
                            *area = if unsafe { GetKeyState(VK_SHIFT as i32) < 0 } {
                                capture::square_between(sel.drawing_origin, point)
                            } else {
                                Rect::between(sel.drawing_origin, point)
                            };
                        }
                        Mark::Blur(area, _) | Mark::Mask(area) => {
                            *area = Rect::between(sel.drawing_origin, point)
                        }
                        Mark::Badge(center, ..) => *center = point,
                        Mark::Text(..) => {}
                    }
                    let after = previous.map_or_else(
                        || mark_bounds(mark),
                        |(last, width)| capture::stroke_bounds(&[last, point], width),
                    );
                    invalidate_area(hwnd, sel.project_rect(cover(before, after)).inset(-20));
                }
                if let Some(bar) = mode_bar.filter(|bar| bar.contains(was) || bar.contains(p)) {
                    invalidate_area(hwnd, bar.inset(-ui::scale(sf, 39)));
                }
                if panel.contains(was) || panel.contains(p) {
                    invalidate_area(hwnd, panel.inset(-ui::scale(sf, 39)));
                }
                if let Some(area) = popover.filter(|area| area.contains(was) || area.contains(p)) {
                    invalidate_area(hwnd, area);
                }
            }
        } else {
            let old = self.hover;
            self.hover = p;
            if hwnd == self.preview_win
                && self
                    .preview
                    .as_ref()
                    .is_some_and(|preview| preview.trim_drag.is_some())
            {
                self.trim(p);
            } else if old != p {
                invalidate(hwnd);
            }
        }
    }

    fn release(&mut self, hwnd: HWND, p: Point) {
        if hwnd == self.recorder {
            if self
                .record
                .as_mut()
                .is_some_and(|record| std::mem::take(&mut record.stop_pressed))
            {
                unsafe { ReleaseCapture() };
                if ui::hit(&self.record_layout(), p) == Some(Action::Stop) {
                    self.stop_recording();
                }
            }
            return;
        }
        if let Some(input) = self.input.as_mut().filter(|input| {
            input.hwnd == hwnd
                && input
                    .palette
                    .as_ref()
                    .is_some_and(|view| view.drag.is_some())
        }) {
            input.pick_color(p);
            input.palette.as_mut().unwrap().drag = None;
            unsafe { ReleaseCapture() };
            invalidate(hwnd);
            return;
        }
        if let Some(pin) = self.pins.get_mut(&(hwnd as isize)) {
            if pin.drag.take().is_some() {
                unsafe {
                    ReleaseCapture();
                }
            }
            return;
        }
        if hwnd == self.preview_win {
            if let Some(preview) = self.preview.as_mut().filter(|v| v.trim_drag.is_some()) {
                preview.trim_drag = None;
                unsafe {
                    ReleaseCapture();
                }
            }
            return;
        }
        if hwnd != self.overlay {
            return;
        }
        let Some(sel) = self.selection.as_ref() else {
            return;
        };
        if sel.region_drag.is_some()
            || sel.shape_drag.is_some()
            || sel.anchor.is_some()
            || sel.drawing.is_some()
            || sel.slider_drag.is_some()
            || sel.toolbar_drag.is_some()
        {
            self.motion(hwnd, p);
            unsafe {
                ReleaseCapture();
            }
        }
        let sel = self.selection.as_mut().unwrap();
        if sel.shape_drag.take().is_some() {
            invalidate(hwnd);
            return;
        }
        sel.drag_buffer.get_mut().take();
        if let Some(drag) = sel.region_drag.take() {
            sel.commit_region(drag.region);
            invalidate(hwnd);
            return;
        }
        if sel.toolbar_drag.take().is_some() {
            invalidate(hwnd);
            return;
        }
        if sel.slider_drag.take().is_some() {
            self.config.tools = sel.tools.clone();
            self.persist();
            return;
        }
        if let Some(mark) = sel.drawing.take() {
            if matches!(mark.geometry(), Some(MarkGeometry::Segment(a, b)) if a == b) {
                invalidate(hwnd);
                return;
            }
            if let Some(area) = mark.rectangle() {
                if area.w < 2 || area.h < 2 {
                    if matches!(mark, Mark::Blur(..)) {
                        let point = sel.drawing_origin;
                        if let Some((index, _)) =
                            sel.edits.iter().enumerate().rev().find(
                                |(_, mark)| matches!(mark, Mark::Blur(rect, _) if rect.contains(point)),
                            )
                        {
                            sel.blur_selection = Some(index);
                        }
                    }
                    invalidate(hwnd);
                    return;
                }
            }
            sel.edits.push(mark);
            if matches!(sel.edits.last(), Some(Mark::Blur(..))) {
                sel.blur_selection = Some(sel.edits.len() - 1);
            }
            if let Some(blur) = sel.live_blur.take() {
                sel.rendered = Some(blur.frame);
            } else {
                sel.render();
            }
            invalidate(hwnd);
            return;
        }
        if sel.anchor.take().is_none() {
            return;
        }
        if sel.target.w < 2 || sel.target.h < 2 {
            sel.target = Rect::default();
            invalidate(hwnd);
            return;
        }
        match sel.mode {
            Mode::Shot => {
                let frame = sel.shot.crop(sel.target);
                self.finish_image(frame);
            }
            Mode::Edit => {
                sel.toolbar_position = None;
                sel.pixels = Some(sel.shot.crop(sel.target));
                sel.render();
                invalidate(hwnd);
            }
            Mode::Video | Mode::Scroll => invalidate(hwnd),
        }
    }

    fn capture_menu(&mut self) {
        let Some(sel) = self.selection.as_ref() else { return };
        if sel.anchor.is_some() || sel.drawing.is_some() || sel.previewing
            || sel.region_drag.is_some() || sel.shape_drag.is_some() { return; }
        if sel.editing() {
            self.act(Action::EditorMenu(EditorMenu::More), Point::default());
            return;
        }
        if sel.area_ready() && sel.mode == Mode::Video {
            self.act(Action::EditorMenu(EditorMenu::Video), Point::default());
            return;
        }
        let mut choices = {
            vec![("Область с разметкой", Action::Edit),
                 ("Сразу в буфер", Action::Shot), ("С прокруткой    L", Action::Scroll)]
        };
        if !sel.editing() && !sel.area_ready() && self.last_region.is_some()
            && matches!(sel.mode, Mode::Shot | Mode::Edit) {
            choices.push(("Повторить область    R", Action::RepeatShot));
        }
        let pos = cursor();
        let index = unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() { return; }
            for (i, (text, _)) in choices.iter().enumerate() {
                AppendMenuW(menu, MF_STRING, i + 1, wide(*text).as_ptr());
            }
            let index = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
                pos.x, pos.y, 0, self.overlay, std::ptr::null());
            DestroyMenu(menu);
            index
        };
        if index > 0 {
            if let Some((_, action)) = choices.get(index as usize - 1) {
                self.act(*action, Point::default());
            }
        }
    }

    fn act(&mut self, action: Action, p: Point) {
        // Never silently discard annotations on a change of capture mode.
        if matches!(action, Action::Video | Action::Scroll | Action::ResetRegion | Action::FullMonitor)
            && self.selection.as_ref().is_some_and(|s| !s.edits.is_empty())
        {
            self.notice("Сначала сохрани снимок или отмени разметку через Ctrl+Z.");
            return;
        }
        match action {
            Action::AreaMenu => self.capture_menu(),
            Action::PreviewShot => {
                if let Some(sel) = self.selection.as_mut().filter(|s| s.editing()) {
                    sel.previewing = !sel.previewing;
                    sel.editor_menu = None;
                    invalidate(self.overlay);
                }
            }
            Action::MoveRegion => {
                if let Some(sel) = self.selection.as_mut() {
                    sel.move_region = !sel.move_region;
                    sel.blur_selection = None;
                }
                invalidate(self.overlay);
            }
            Action::ResetRegion => {
                if let Some(sel) = self.selection.as_mut() {
                    sel.target = Rect::default();
                    sel.pixels = None;
                    sel.rendered = None;
                    sel.toolbar_position = None;
                    sel.move_region = true;
                }
                invalidate(self.overlay);
            }
            Action::FullMonitor => {
                if let Some(sel) = self.selection.as_mut() {
                    sel.drag_monitor = if sel.target.w >= 2 {
                        sel.drag_monitor
                    } else {
                        sel.toolbar_position
                            .map_or(sel.panel_monitor, |(_, screen)| screen)
                    };
                    sel.target = sel.drag_monitor;
                    if sel.mode == Mode::Shot {
                        let frame = sel.shot.crop(sel.target);
                        self.finish_image(frame);
                        return;
                    }
                    if sel.mode == Mode::Edit {
                        sel.pixels = Some(sel.shot.crop(sel.target));
                        sel.render();
                    }
                }
                invalidate(self.overlay);
            }
            Action::Shot => self.set_mode(Mode::Shot),
            Action::RepeatShot => self.repeat_region(),
            Action::Edit => self.set_mode(Mode::Edit),
            Action::Video => self.set_mode(Mode::Video),
            Action::Scroll => self.set_mode(Mode::Scroll),
            Action::BeginScroll => self.begin_scroll(),
            Action::ManualScroll => self.manual_scroll(),
            Action::FinishScroll => self.finish_scroll("Снимок скопирован."),
            Action::CancelScroll => self.cancel_scroll(),
            Action::Close => {
                if self.selection.is_some() {
                    self.close_capture();
                } else {
                    let p = cursor();
                    if self.preview.is_some() && window_area(self.preview_win).contains(p) {
                        hide(self.preview_win);
                    } else {
                        self.cancel_remap();
                        hide(self.settings);
                    }
                }
            }
            Action::Tool(tool) | Action::ToolOption(tool) => {
                if let Some(sel) = self.selection.as_mut().filter(|s| s.editing()) {
                    if sel.tool != tool || sel.move_region {
                        sel.blur_selection = None;
                    }
                    sel.tool = tool;
                    if !matches!(action, Action::ToolOption(_)) {
                        sel.editor_menu = None;
                    }
                    sel.move_region = false;
                    if sel.tools.remember(tool) {
                        self.config.tools = sel.tools.clone();
                        self.persist();
                    }
                    invalidate(self.overlay);
                }
            }
            Action::EditorMenu(menu) => {
                if let Some(sel) = self.selection.as_mut() {
                    sel.editor_menu = (sel.editor_menu != Some(menu)).then_some(menu);
                    invalidate(self.overlay);
                }
            }
            Action::Color(index) => {
                if let Some(sel) = self.selection.as_mut() {
                    if let Some(tool) = sel.editor_menu.and_then(|m| sel.options_tool(m)).filter(|t| t.has_color()) {
                        sel.tools.edit(tool).color = capture::COLORS[index];
                        self.config.tools = sel.tools.clone();
                        self.persist();
                        invalidate(self.overlay);
                    }
                }
            }
            Action::Undo => self.undo(),
            Action::Pin => {
                if let Some(frame) = self
                    .selection
                    .as_ref()
                    .and_then(|s| s.rendered.as_ref())
                    .cloned()
                {
                    let frame = Rc::new(frame);
                    self.last = Some(frame.clone());
                    self.remember_region();
                    let original = self.selection.as_ref().and_then(|sel| sel.pin_target);
                    if let Some(pin) = original.and_then(|id| self.pins.get_mut(&id)) {
                        pin.frame = frame;
                        self.close_capture();
                    } else {
                        self.close_capture();
                        self.pin(frame);
                    }
                }
            }
            Action::CopyShot => {
                if let Some(frame) = self
                    .selection
                    .as_ref()
                    .and_then(|s| s.rendered.as_ref())
                    .cloned()
                {
                    self.finish_image(frame);
                }
            }
            Action::SaveShot => self.save_shot(),
            Action::BlurStrength | Action::StrokeWidth => {
                if let Some(sel) = self.selection.as_ref() {
                    let (panel, bounds, sf) = self.overlay_position(sel);
                    let param = Self::editor_popover(sel, panel, bounds, sf).and_then(|(popover, menu)| {
                        let tool = sel.options_tool(menu)?;
                        Self::editor_slider(menu, tool, popover, sf, action).map(|track| (tool, track))
                    });
                    if let Some((tool, track)) = param {
                        let sel = self.selection.as_mut().unwrap();
                        sel.slider_drag = Some((action, tool, track));
                        set_edit_param(sel, action, tool, track, p);
                        unsafe { SetCapture(self.overlay); }
                        invalidate(self.overlay);
                    }
                }
            }
            Action::MovePanel => {}
            Action::CustomColor => {
                if let Some(tool) = self.selection.as_ref().and_then(|s| s.editor_menu.and_then(|m| s.options_tool(m))).filter(|t|t.has_color()) {
                    self.open_input(InputKind::Color(tool));
                }
            }
            Action::VideoFps(fps) => {
                if let Some(sel) = self.selection.as_mut() {
                    sel.fps = fps;
                    self.config.fps = fps;
                    self.persist();
                    invalidate(self.overlay);
                }
            }
            Action::Start => self.start_recording(),
            Action::Stop => self.stop_recording(),
            Action::Mic | Action::Sound => {
                if let Some(sel) = self.selection.as_mut() {
                    if action == Action::Mic {
                        sel.mic = !sel.mic;
                    } else {
                        sel.sound = !sel.sound;
                    }
                    invalidate(self.overlay);
                } else {
                    if action == Action::Mic {
                        self.config.mic = !self.config.mic;
                    } else {
                        self.config.sound = !self.config.sound;
                    }
                    self.persist();
                    invalidate(self.settings);
                }
            }
            Action::Folder => self.open_input(InputKind::Folder),
            Action::Hotkey(pin) => {
                self.listen = Some(pin);
                self.settings_status = "Нажми новое сочетание. Esc отменяет.".into();
                hotkey::listen(true);
                invalidate(self.settings);
            }
            Action::DefaultMode(mode) => {
                self.config.default_mode = mode;
                self.persist();
                invalidate(self.settings);
            }
            Action::Remember => {
                self.config.remember_mode = !self.config.remember_mode;
                self.persist();
                invalidate(self.settings);
            }
            Action::Fps(fps) => {
                self.config.fps = fps;
                self.persist();
                invalidate(self.settings);
            }
            Action::Cursor => {
                self.config.cursor = !self.config.cursor;
                self.persist();
                invalidate(self.settings);
                invalidate(self.overlay);
            }
            Action::Autorun => self.toggle_autorun(),
            Action::NativeSnipping => self.restore_owned_snipping_policy(),
            Action::SnippingShortcut => {
                self.cancel_remap();
                self.settings_status = self
                    .toggle_snipping_shortcut()
                    .unwrap_or_else(|error| error);
                invalidate(self.settings);
            }
            Action::Update => self.manual_update(),
            Action::Mp4 | Action::Gif => {
                if let Some(view) = self.preview.as_mut().filter(|v| !v.busy) {
                    view.format = if action == Action::Mp4 {
                        Format::Mp4
                    } else {
                        Format::Gif
                    };
                    view.quality = if view.format == Format::Mp4 {
                        self.config.mp4_quality
                    } else {
                        self.config.gif_quality
                    };
                    view.status.clear();
                    invalidate(self.preview_win);
                }
            }
            Action::Quality(index) => {
                if let Some(view) = self.preview.as_mut().filter(|v| !v.busy) {
                    view.quality = Quality::ALL[index];
                    if view.format == Format::Mp4 {
                        self.config.mp4_quality = view.quality;
                    } else {
                        self.config.gif_quality = view.quality;
                    }
                    self.persist();
                    invalidate(self.preview_win);
                }
            }
            Action::SaveExport => self.export_clip(false),
            Action::CopyExport => self.export_clip(true),
            Action::Play => {
                if let Some(view) = self.preview.as_ref() {
                    shell_open(&view.record.path);
                }
            }
            Action::Reveal => {
                if let Some(view) = self.preview.as_ref() {
                    show_in_folder(&view.record.path);
                }
            }
            Action::InputOk => self.close_input(true),
            Action::InputCancel => self.close_input(false),
        }
    }

    fn activate_setting(&mut self, control: crate::settings::Control, p: Point) {
        use crate::settings::Control;
        let hwnd = self.settings;
        if control == Control::Exit {
            self.cancel_remap();
            hide(self.settings);
            self.exit();
            return;
        }
        if control == Control::Close {
            self.cancel_remap();
            hide(self.settings);
            return;
        }
        if let Control::Tab(section) = control {
            self.cancel_remap();
            self.settings_section = section;
            invalidate(hwnd);
            return;
        }
        let action = match control {
            Control::Close | Control::Exit | Control::Tab(_) => unreachable!(),
            Control::History => {
                self.cancel_remap();
                std::thread::spawn(|| {
                    use native_contracts::{Action, runtime::{request,Catalog}};
                    if let (Ok(c),Ok(req))=(Catalog::current(), request("native.srez",Action::ClipOpen {})){
                        let _ = c.dispatch(&req);
                    }
                });
                return;
            }
            Control::Capture => Action::Hotkey(false),
            Control::Pin => Action::Hotkey(true),
            Control::ChooseMode(mode) => Action::DefaultMode(mode),
            Control::Remember => Action::Remember,
            Control::Folder => Action::Folder,
            Control::ChooseFps(fps) => Action::Fps(fps),
            Control::Mic => Action::Mic,
            Control::Sound => Action::Sound,
            Control::Cursor => Action::Cursor,
            Control::Autorun => Action::Autorun,
            Control::Snipping => Action::NativeSnipping,
            Control::SnippingShortcut => Action::SnippingShortcut,
            Control::Update => Action::Update,
        };
        self.act(action, p);
    }

    fn settings_key(&mut self, key: u16, l: LPARAM) -> bool {
        if self.listen.is_some() {
            return false; // Existing remap and Esc handling owns this mode.
        }
        let down = |v| unsafe { GetKeyState(i32::from(v)) < 0 };
        if down(VK_CONTROL) || down(VK_MENU) || down(VK_LWIN) || down(VK_RWIN) {
            return false;
        }
        use crate::settings;
        match key {
            VK_TAB => {
                self.hover = Point::new(-1, -1);
                self.settings_focus = settings::next_focus(
                    self.settings_section,
                    self.clip_available,
                    self.snipping_status == crate::snipping::Status::Blocked,
                    self.settings_focus,
                    down(VK_SHIFT),
                );
                invalidate(self.settings);
                true
            }
            VK_RETURN | VK_SPACE if self.settings_focus.is_some() => {
                // A held activation key must not toggle the same action repeatedly.
                if l & (1 << 30) == 0 {
                    let control = self.settings_focus.unwrap();
                    if settings::focus_area(
                        self.settings_section, self.clip_available,
                        self.snipping_status == crate::snipping::Status::Blocked, control
                    )
                        .is_some()
                    {
                        self.activate_setting(control, Point::default());
                        invalidate(self.settings);
                    }
                }
                true
            }
            VK_ESCAPE => {
                hide(self.settings);
                true
            }
            _ => false,
        }
    }

    fn key(&mut self, hwnd: HWND, key: u16) -> bool {
        if self.input.as_ref().is_some_and(|input| input.hwnd == hwnd)
            && matches!(key, VK_ESCAPE | VK_RETURN)
        {
            self.close_input(key == VK_RETURN);
            return true;
        }
        if hwnd == self.settings && key == VK_TAB && self.listen.is_none() && unsafe { GetKeyState(VK_CONTROL as i32) < 0 } {
            self.settings_section = self.settings_section.next(unsafe {GetKeyState(VK_SHIFT as i32)<0});
            if self.settings_focus.is_some() {
                self.settings_focus = Some(crate::settings::Control::Tab(self.settings_section));
            }
            invalidate(hwnd);
            return true;
        }
        if hwnd == self.settings && key == VK_ESCAPE && self.listen.is_some() {
            self.cancel_remap();
            invalidate(hwnd);
            return true;
        }
        if hwnd == self.settings && key == VK_DELETE && self.listen == Some(true) {
            self.cancel_remap();
            if self.register_pin(None).is_ok() {
                self.config.pin = None;
                self.persist();
            }
            invalidate(hwnd);
            return true;
        }
        if hwnd == self.overlay {
            if self.selection.as_ref().is_some_and(|s| s.previewing) && key == VK_ESCAPE {
                self.act(Action::PreviewShot, Point::default());
                return true;
            }
            if key == VK_ESCAPE {
                if let Some(sel) = self.selection.as_mut() {
                    if sel.editor_menu.take().is_some() {
                        if sel.slider_drag.take().is_some() {
                            unsafe { ReleaseCapture() };
                        }
                        invalidate(hwnd);
                        return true;
                    }
                    if sel.cancel_shape_drag() {
                        unsafe { ReleaseCapture() };
                        invalidate(hwnd);
                        return true;
                    }
                    if let Some(drag) = sel.region_drag.take() {
                        sel.target = drag.region;
                        sel.drag_buffer.get_mut().take();
                        unsafe { ReleaseCapture() };
                        invalidate(hwnd);
                        return true;
                    }
                }
            }
            if let Some(sel) = self.selection.as_mut().filter(|sel| {
                (sel.area_ready() || (sel.editing() && sel.move_region && !sel.previewing && sel.pin_target.is_none()))
                    && sel.region_drag.is_none()
                    && sel.shape_drag.is_none()
                    && sel.drawing.is_none()
            }) {
                let step = if unsafe { GetKeyState(VK_SHIFT as i32) < 0 } {
                    10
                } else {
                    1
                };
                let delta = match key {
                    VK_LEFT => Some((-step, 0)),
                    VK_RIGHT => Some((step, 0)),
                    VK_UP => Some((0, -step)),
                    VK_DOWN => Some((0, step)),
                    _ => None,
                };
                if let Some((x, y)) = delta {
                    let original = sel.target;
                    sel.target = capture::adjust_region(
                        original,
                        RegionHandle::Move,
                        x,
                        y,
                        sel.frame_bounds(),
                    );
                    sel.commit_region(original);
                    invalidate(hwnd);
                    return true;
                }
            }
            if key == VK_ESCAPE {
                self.close_capture();
                return true;
            }
            let control = unsafe { GetKeyState(VK_CONTROL as i32) < 0 };
            if !control && key == b'L' as u16
                && self.selection.as_ref().is_some_and(|s| !s.editing() && s.anchor.is_none())
            {
                self.act(Action::Scroll, Point::default());
                return true;
            }
            if !control
                && key == b'R' as u16
                && self.last_region.is_some()
                && self.selection.as_ref().is_some_and(|sel| {
                    matches!(sel.mode, Mode::Shot | Mode::Edit)
                        && sel.anchor.is_none()
                        && !sel.editing()
                })
            {
                self.repeat_region();
                return true;
            }
            if control {
                let action = match key as u8 {
                    b'C' => Some(Action::CopyShot),
                    b'S' => Some(Action::SaveShot),
                    b'Z' => Some(Action::Undo),
                    _ => None,
                };
                if let Some(action) = action {
                    self.act(action, Point::default());
                    return true;
                }
            }
            if key == VK_RETURN && self.selection.as_ref().is_some_and(|sel| {
                sel.editing() && sel.drawing.is_none() && sel.region_drag.is_none()
                    && sel.shape_drag.is_none() && sel.editor_menu.is_none()
            }) {
                let pinned = self.selection.as_ref().unwrap().pin_target.is_some();
                self.act(if pinned { Action::Pin } else { Action::CopyShot }, Point::default());
                return true;
            }
            if key == VK_RETURN && self.selection.as_ref().is_some_and(Selection::area_ready) {
                if self
                    .selection
                    .as_ref()
                    .is_some_and(|sel| sel.mode == Mode::Scroll)
                {
                    self.begin_scroll();
                } else {
                    self.start_recording();
                }
                return true;
            }
        }
        if key == VK_ESCAPE && (hwnd == self.settings || hwnd == self.preview_win) {
            hide(hwnd);
            return true;
        }
        false
    }

    fn undo(&mut self) {
        if let Some(sel) = self.selection.as_mut() {
            if sel.cancel_shape_drag() {
                unsafe { ReleaseCapture() };
            } else {
                sel.edits.pop();
                sel.blur_selection = None;
                sel.render();
            }
            invalidate(self.overlay);
        }
    }
    fn finish_image(&mut self, frame: Frame) {
        let frame = Rc::new(frame);
        self.last = Some(frame.clone());
        let result = copy_image(self.service, &frame);
        if let Err(e) = result {
            self.notice(&e);
            return;
        }
        self.remember_region();
        self.close_capture();
    }

    fn remember_region(&mut self) {
        if let Some(sel) = self
            .selection
            .as_ref()
            .filter(|sel| sel.pin_target.is_none())
        {
            if sel.target.w >= 2 && sel.target.h >= 2 {
                self.last_region = Some(sel.target.offset(sel.desk.x, sel.desk.y));
            }
        }
    }

    fn repeat_region(&mut self) {
        if self.record.is_some() || self.scroll.is_some() {
            self.notice("Сначала заверши текущий захват.");
            return;
        }
        let Some(region) = self.last_region else {
            return;
        };
        if region.intersect(desktop()) != region {
            self.notice("Предыдущая область теперь за пределами экрана. Выдели её заново.");
            return;
        }
        let frame = self
            .selection
            .as_ref()
            .filter(|sel| region.intersect(sel.desk) == region)
            .map(|sel| sel.shot.crop(region.offset(-sel.desk.x, -sel.desk.y)));
        self.close_capture();
        let frame = frame.or_else(|| {
            unsafe { DwmFlushForCapture() };
            grab(region)
        });
        if let Some(frame) = frame {
            self.finish_image(frame);
        } else {
            self.notice("Не удалось снять предыдущую область.");
        }
    }

    fn save_shot(&mut self) {
        let Some(frame) = self
            .selection
            .as_ref()
            .and_then(|s| s.rendered.as_ref())
            .cloned()
        else {
            return;
        };
        let _ = std::fs::create_dir_all(&self.config.folder);
        let path = self.config.folder.join(format!("{}.png", video::name()));
        if let Some(path) = save_dialog(self.overlay, &path, "png") {
            match frame.save_png(&path) {
                Ok(()) => {
                    self.last = Some(Rc::new(frame));
                    self.remember_region();
                    self.close_capture();
                    self.notice("Снимок сохранён.");
                }
                Err(error) => self.notice(&format!("Не удалось сохранить снимок. {error}")),
            }
        }
    }
    fn pin_last(&mut self) {
        if let Some(frame) = self.last.clone() {
            self.pin(frame);
        } else {
            self.notice("Сначала сделай снимок, чтобы закрепить его.");
        }
    }
    fn open_input(&mut self, kind: InputKind) {
        if self.input.is_some() {
            return;
        }
        self.cancel_remap();
        let (m, _, work) = monitor(cursor());
        let (width, height) = if matches!(kind, InputKind::Color(_)) {
            (palette::WIDTH, palette::HEIGHT)
        } else {
            (464, 154)
        };
        let sf = fitting_scale(monitor_scale(m), work, width, height);
        let s = |x| ui::scale(sf, x);
        let mut palette = None;
        let (value, field) = match kind {
            InputKind::Folder => (
                self.config.folder.as_os_str().to_owned(),
                Rect::new(16, 54, 432, 35),
            ),
            InputKind::Text(_) => ("".into(), Rect::new(16, 54, 432, 35)),
            InputKind::Color(tool) => {
                let color = self
                    .selection
                    .as_ref()
                    .map_or(self.config.custom_color, |sel| sel.tools.get(tool).color);
                let input = ColorInput::new(color);
                let value = input.picker.hex().into();
                palette = Some(input);
                (value, Rect::new(225, 279, 111, 32))
            }
        };
        let rect = center(work, s(width), s(height));
        unsafe {
            let hwnd = make("Срез · Ввод", WS_EX_TOOLWINDOW | WS_EX_TOPMOST, rect);
            if hwnd.is_null() {
                return;
            }
            let edit = CreateWindowExW(
                WS_EX_CLIENTEDGE,
                wide("EDIT").as_ptr(),
                wide(value).as_ptr(),
                WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
                s(field.x),
                s(field.y),
                s(field.w),
                s(field.h),
                hwnd,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            if edit.is_null() {
                DestroyWindow(hwnd);
                return;
            }
            let font = make_font(s(16), false);
            SendMessageW(edit, WM_SETFONT, font as usize, 1);
            if palette.is_some() {
                SendMessageW(edit, EM_SETLIMITTEXT, 7, 0);
            }
            SendMessageW(edit, 0x00b1, 0, -1);
            self.input = Some(Input {
                kind,
                hwnd,
                edit,
                scale: sf,
                font,
                palette,
            });
            place(hwnd, rect, true);
            foreground(hwnd);
            SetFocus(edit);
        }
    }
    fn close_input(&mut self, apply: bool) {
        let palette_input = self
            .input
            .as_mut()
            .filter(|input| apply && input.palette.is_some());
        let color = if let Some(input) = palette_input {
            let Some(color) = input.hex_value() else {
                input.palette.as_mut().unwrap().invalid_hex = true;
                invalidate(input.hwnd);
                unsafe { SetFocus(input.edit) };
                return;
            };
            Some(color)
        } else {
            None
        };
        let Some(input) = self.input.take() else {
            return;
        };
        let mut value = Vec::new();
        unsafe {
            if apply && color.is_none() {
                let len = GetWindowTextLengthW(input.edit);
                value.resize((len + 1) as usize, 0);
                GetWindowTextW(input.edit, value.as_mut_ptr(), len + 1);
                value.truncate(len as usize);
            }
            DestroyWindow(input.hwnd);
            DeleteObject(input.font);
        }
        match input.kind {
            InputKind::Text(p) => {
                if let Some(sel) = self.selection.as_mut() {
                    let text = String::from_utf16_lossy(&value);
                    if !text.trim().is_empty() {
                        sel.edits.push(Mark::Text(p, text, sel.tools.get(Tool::Text).color));
                        sel.render();
                    }
                    invalidate(self.overlay);
                    foreground(self.overlay);
                }
            }
            InputKind::Color(tool) => {
                if let Some(color) = color {
                    if let Some(sel) = self.selection.as_mut() {
                        sel.tools.edit(tool).color = color;
                        self.config.tools = sel.tools.clone();
                    }
                    self.config.custom_color = color;
                    self.persist();
                }
                invalidate(self.overlay);
                foreground(self.overlay);
            }
            InputKind::Folder => {
                if apply && !value.is_empty() {
                    use std::os::windows::ffi::OsStringExt;
                    let path = PathBuf::from(std::ffi::OsString::from_wide(&value));
                    if path.is_absolute() && std::fs::create_dir_all(&path).is_ok() {
                        self.config.folder = path;
                        self.persist();
                        self.settings_status = "Папка сохранена".into();
                    } else {
                        self.settings_status = "Укажи полный путь к доступной папке.".into();
                    }
                }
                invalidate(self.settings);
                foreground(self.settings);
            }
        }
    }
    fn sync_snipping_hook(&self) {
        hotkey::enable(self.hook_ok && self.config.take_snipping_shortcut && self.integration_enabled);
    }

    fn reconcile_windows_binding(
        &mut self,
        enabled: bool,
    ) -> Option<native_bridge::integration_binding::Binding> {
        use native_bridge::integration_binding::Binding;
        self.integration_enabled = enabled;
        if !enabled {
            // Deactivate before touching the alternative key. The event handler
            // also rejects a queued message for the old Win+Shift+S combination.
            self.sync_snipping_hook();
        }
        let target = self.config.capture_binding_for(enabled);
        let good = match self.register_primary(target) {
            Ok(()) => {
                self.sync_snipping_hook();
                self.settings_status.clear();
                !enabled || !self.config.take_snipping_shortcut || hotkey::primary_enabled()
            }
            Err(error) => {
                self.settings_status = error;
                false
            }
        };
        invalidate(self.settings);
        if !good {
            return None;
        }
        Some(if hotkey::primary_enabled() { Binding::Owned } else { Binding::NotOwned })
    }

    fn restore_owned_snipping_policy(&mut self) {
        use crate::snipping::{self, Status};
        self.cancel_remap();
        if snipping::status() != Status::Blocked {
            self.snipping_status = snipping::status();
            return;
        }
        let result = snipping::restore();
        self.snipping_status = snipping::status();
        self.settings_focus = None;
        self.settings_status = match result {
            Ok(_) => "Старый запрет Среза снят. Назначение хоткея сохранено.".into(),
            Err(error) => format!("Не удалось снять старый запрет Среза. {error}"),
        };
        invalidate(self.settings);
    }

    fn toggle_snipping_shortcut(&mut self) -> Result<String, String> {
        let take = !self.config.take_snipping_shortcut;
        if take && self.integration_enabled && !self.hook_ok {
            return Err("Срез не смог подключить системный хоткей.".into());
        }
        let previous = self.capture_hotkey;
        self.config.take_snipping_shortcut = take;
        if let Err(error) = self.register_primary(self.config.capture_binding_for(self.integration_enabled)) {
            self.config.take_snipping_shortcut = !take;
            if let Some(key) = previous {
                let _ = self.register_primary(key);
            }
            return Err(error);
        }
        if let Err(error) = self.config.save(&self.config_path) {
            self.config.take_snipping_shortcut = !take;
            if let Some(key) = previous {
                let _ = self.register_primary(key);
            }
            return Err(format!("Не удалось сохранить настройку. {error}"));
        }
        self.sync_snipping_hook();
        Ok(if take && !self.integration_enabled {
            "Выбор сохранён. Пока связь выключена, сочетание остаётся у Windows.".into()
        } else if take {
            "Win + Shift + S передано Срезу.".into()
        } else {
            "Win + Shift + S возвращено Windows.".into()
        })
    }

    fn toggle_autorun(&mut self) {
        let enable = !self.config.autorun;
        let result = (|| -> Result<(), String> {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let sub = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
            let name = wide("Srez");
            let mut handle: HKEY = null_mut();
            unsafe {
                let code = RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    sub.as_ptr(),
                    0,
                    null(),
                    0,
                    KEY_SET_VALUE,
                    null(),
                    &mut handle,
                    null_mut(),
                );
                if code != ERROR_SUCCESS {
                    return Err(format!("Windows вернула код {code}."));
                }
                let result = if enable {
                    let mut string = std::ffi::OsString::from("\"");
                    string.push(exe);
                    string.push("\"");
                    let data = wide(string);
                    RegSetValueExW(
                        handle,
                        name.as_ptr(),
                        0,
                        REG_SZ,
                        data.as_ptr().cast(),
                        (data.len() * 2) as u32,
                    )
                } else {
                    RegDeleteValueW(handle, name.as_ptr())
                };
                RegCloseKey(handle);
                if result == ERROR_SUCCESS || (!enable && result == ERROR_FILE_NOT_FOUND) {
                    Ok(())
                } else {
                    Err(format!("Windows вернула код {result}."))
                }
            }
        })();
        match result {
            Ok(()) => {
                self.config.autorun = enable;
                self.persist();
                self.settings_status.clear();
            }
            Err(err) => self.settings_status = format!("Не удалось изменить автозапуск. {err}"),
        }
        invalidate(self.settings);
    }
}
fn window_area(hwnd: HWND) -> Rect {
    let mut bounds: RECT = unsafe { zeroed() };
    unsafe {
        GetWindowRect(hwnd, &mut bounds);
    }
    rect(bounds)
}
fn invalidate_area(hwnd: HWND, r: Rect) {
    if r.w > 0 && r.h > 0 {
        unsafe {
            InvalidateRect(hwnd, &win_rect(r), 0);
        }
    }
}
fn cover(a: Rect, b: Rect) -> Rect {
    if a.w == 0 || a.h == 0 {
        return b;
    }
    if b.w == 0 || b.h == 0 {
        return a;
    }
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect::new(
        x,
        y,
        a.right().max(b.right()) - x,
        a.bottom().max(b.bottom()) - y,
    )
}
fn region_cursor(handle: RegionHandle) -> windows_sys::core::PCWSTR {
    match handle {
        RegionHandle::Move => IDC_SIZEALL,
        RegionHandle::Side { horizontal: true, .. } => IDC_SIZEWE,
        RegionHandle::Side { .. } => IDC_SIZENS,
        RegionHandle::Corner { left, top } if left == top => IDC_SIZENWSE,
        RegionHandle::Corner { .. } => IDC_SIZENESW,
    }
}
fn mark_cursor(handle: MarkHandle) -> windows_sys::core::PCWSTR {
    match handle {
        MarkHandle::Move => IDC_SIZEALL,
        MarkHandle::Corner { left, top } => region_cursor(RegionHandle::Corner { left, top }),
        MarkHandle::Endpoint { .. } => IDC_CROSS,
    }
}
fn mark_bounds(mark: &Mark) -> Rect {
    match mark {
        Mark::Arrow(a, b, _, width) => capture::stroke_bounds(&[*a, *b], *width).inset(-14),
        Mark::Line(a, b, _, width) => capture::stroke_bounds(&[*a, *b], *width),
        Mark::Pen(points, _, width)
        | Mark::BlurBrush(points, width, _)
        | Mark::Highlight(points, _, width) => capture::stroke_bounds(points, *width),
        Mark::Box(r, _, width) | Mark::Ellipse(r, _, width) => r.inset(-(*width as i32)),
        Mark::Blur(r, _) | Mark::Mask(r) => r.inset(-3),
        Mark::Text(p, _, _) => Rect::new(p.x, p.y, 1, 1),
        Mark::Badge(p, number, _) => {
            Rect::new(p.x, p.y, 1, 1).inset(-capture::badge_radius(*number))
        }
    }
}
fn set_edit_param(sel: &mut Selection, action: Action, tool: Tool, slider: Rect, p: Point) {
    let fraction = ((p.x - slider.x) as f64 / slider.w.max(1) as f64).clamp(0., 1.);
    match action {
        Action::StrokeWidth => {
            if let Some((_, min, max)) = tool.width_limits() {
                let value = (min as f64 + fraction * (max - min) as f64).round() as u32;
                sel.tools.edit(tool).width = value;
            }
        }
        Action::BlurStrength if tool.has_strength() => {
            let value = (3. + fraction * 37.).round() as u32;
            sel.tools.edit(tool).strength = value;
            // Adjust an existing blur only if the user explicitly selected that same area.
            if tool == Tool::Blur && sel.tool == Tool::Blur
                && let Some(Mark::Blur(_, strength)) = sel.blur_selection.and_then(|i| sel.edits.get_mut(i))
                && *strength != value
            {
                *strength = value;
                sel.render();
            }
        }
        _ => {}
    }
}
fn timeline_at(bar: Rect, p: Point) -> f64 {
    ((p.x - bar.x) as f64 / bar.w.max(1) as f64).clamp(0., 1.)
}

fn scroll_point(region: Rect) -> POINT {
    POINT {
        x: region.x + region.w / 2,
        y: region.y + region.h / 2,
    }
}

impl App {
    fn begin_scroll(&mut self) {
        let Some(sel) = self
            .selection
            .as_ref()
            .filter(|sel| sel.mode == Mode::Scroll && sel.area_ready())
        else {
            return;
        };
        let region = sel.target.offset(sel.desk.x, sel.desk.y);
        let (handle, _, work) =
            monitor(Point::new(region.x + region.w / 2, region.y + region.h / 2));
        self.bar_scale = fitting_scale(monitor_scale(handle), work, 460, 92);
        let size = |n| ui::scale(self.bar_scale, n);
        let (w, h) = (size(460), size(92));
        let margin = size(10);
        let x = (region.x + (region.w - w) / 2).clamp(work.x, (work.right() - w).max(work.x));
        let bar = if region.y >= work.y + h + margin {
            Rect::new(x, region.y - h - margin, w, h)
        } else if region.bottom() + h + margin <= work.bottom() {
            Rect::new(x, region.bottom() + margin, w, h)
        } else if region.right() + w + margin <= work.right() {
            Rect::new(region.right() + margin, work.y, w, h)
        } else if region.x >= work.x + w + margin {
            Rect::new(region.x - w - margin, work.y, w, h)
        } else {
            Rect::new(x, work.y, w, h)
        };
        self.close_capture();
        unsafe { DwmFlushForCapture() };
        let Some(frame) = grab(region) else {
            self.notice("Не удалось снять первую часть длинного снимка.");
            return;
        };
        let source = unsafe { GetAncestor(WindowFromPoint(scroll_point(region)), GA_ROOT) };
        self.scroll = Some(ScrollCapture {
            region,
            source,
            frames: ScrollStack::new(frame),
            drive: ScrollDrive::Auto(AutoProgress::default()),
            status: "Снимаем страницу…",
        });
        place(self.recorder, bar, true);
        if unsafe { SetTimer(self.service, SCROLL_TIMER, SCROLL_SETTLE_MS, None) } == 0
            || !self.scroll_wheel()
        {
            self.manual_scroll();
        }
    }

    fn scroll_window(&self) -> Option<(HWND, POINT)> {
        let scroll = self.scroll.as_ref()?;
        let point = scroll_point(scroll.region);
        let target = unsafe { WindowFromPoint(point) };
        if scroll.source.is_null() || unsafe { GetAncestor(target, GA_ROOT) } != scroll.source {
            return None;
        }
        Some((target, point))
    }

    fn scroll_wheel(&self) -> bool {
        let Some(ScrollCapture {
            drive: ScrollDrive::Auto(progress),
            ..
        }) = &self.scroll
        else {
            return false;
        };
        let Some((target, point)) = self.scroll_window() else {
            return false;
        };
        let delta = (progress.wheel_delta() as u16 as usize) << 16;
        let position = (point.x as u16 as u32) | ((point.y as u16 as u32) << 16);
        unsafe { PostMessageW(target, WM_MOUSEWHEEL, delta, position as LPARAM) != 0 }
    }

    fn scroll_frame(&self) -> Option<Frame> {
        let region = self.scroll.as_ref()?.region;
        let bar = window_area(self.recorder);
        let overlap = region.intersect(bar);
        if overlap.w == 0 || overlap.h == 0 {
            return grab(region);
        }
        hide(self.recorder);
        unsafe { DwmFlushForCapture() };
        let frame = grab(region);
        place(self.recorder, bar, true);
        frame
    }

    fn scroll_tick(&mut self) {
        let Some(scroll) = &self.scroll else { return };
        if matches!(scroll.drive, ScrollDrive::Stopped) {
            return;
        }
        let manual = matches!(scroll.drive, ScrollDrive::Manual);
        if self.scroll_window().is_none() {
            if manual {
                self.scroll_status("Открой исходное окно, чтобы продолжить.");
            } else {
                self.stop_scroll("Окно сменилось. Можно скопировать готовую часть.");
            }
            return;
        }
        let Some(frame) = self.scroll_frame() else {
            self.stop_scroll("Захват прервался. Можно скопировать готовую часть.");
            return;
        };
        let scroll = self.scroll.as_mut().unwrap();
        let result = if matches!(&scroll.drive, ScrollDrive::Auto(progress) if progress.rewinding())
        {
            if scroll.frames.matches_previous(&frame) {
                Append::Same
            } else {
                Append::NoOverlap
            }
        } else {
            scroll.frames.push(frame)
        };
        if result == Append::Added {
            invalidate(self.recorder);
        }
        let ScrollDrive::Auto(progress) = &mut scroll.drive else {
            match result {
                Append::Added | Append::Same => {
                    self.scroll_status("Прокручивай страницу вниз. Кадры добавляются сами.")
                }
                Append::NoOverlap => {
                    self.scroll_status("Этот участок пропущен. Снятое можно скопировать.")
                }
                Append::Limit => self.stop_scroll("Достигнут предел размера снимка."),
            }
            return;
        };
        match progress.after(result) {
            ScrollStep::Advance => {
                self.scroll_status("Снимаем страницу…");
                if !self.scroll_wheel() {
                    self.stop_scroll("Прокрутка прервалась. Можно скопировать готовую часть.");
                }
            }
            ScrollStep::Rewind => {
                self.scroll_status("Пробуем прокрутить меньшим шагом…");
                if !self.scroll_wheel() {
                    self.stop_scroll("Дальше снять не удалось. Можно скопировать готовую часть.");
                }
            }
            ScrollStep::Resample => {}
            ScrollStep::Complete => self.finish_scroll(if result == Append::Limit {
                "Достигнут предел размера. Снимок скопирован."
            } else {
                "Длинный снимок скопирован."
            }),
            ScrollStep::Manual => self.manual_scroll(),
            ScrollStep::Stop => {
                self.stop_scroll("Дальше снять не удалось. Можно скопировать готовую часть.")
            }
        }
    }

    fn scroll_status(&mut self, status: &'static str) {
        if let Some(scroll) = self
            .scroll
            .as_mut()
            .filter(|scroll| scroll.status != status)
        {
            scroll.status = status;
            invalidate(self.recorder);
        }
    }

    fn manual_scroll(&mut self) {
        if let Some(scroll) = &mut self.scroll {
            scroll.drive = ScrollDrive::Manual;
            if unsafe { SetTimer(self.service, SCROLL_TIMER, SCROLL_SAMPLE_MS, None) } != 0 {
                self.scroll_status("Прокручивай страницу вниз. Кадры добавляются сами.");
            } else {
                self.stop_scroll("Захват прервался. Можно скопировать готовую часть.");
            }
        }
    }

    fn stop_scroll(&mut self, status: &'static str) {
        unsafe { KillTimer(self.service, SCROLL_TIMER) };
        if let Some(scroll) = &mut self.scroll {
            scroll.drive = ScrollDrive::Stopped;
        }
        self.scroll_status(status);
    }

    fn finish_scroll(&mut self, status: &'static str) {
        let Some(scroll) = self.scroll.as_ref() else {
            return;
        };
        if let Err(error) = copy_image(self.service, scroll.frames.image()) {
            self.stop_scroll("Не удалось скопировать. Попробуй ещё раз.");
            self.notice(&error);
            return;
        }
        let scroll = self.scroll.take().unwrap();
        self.last = Some(Rc::new(scroll.frames.finish()));
        self.cancel_scroll();
        self.notice(status);
    }

    fn cancel_scroll(&mut self) {
        unsafe { KillTimer(self.service, SCROLL_TIMER) };
        self.scroll = None;
        hide(self.recorder);
    }

    fn start_recording(&mut self) {
        if self.preview.as_ref().is_some_and(|v| v.busy) {
            self.notice("Дождись завершения текущего экспорта.");
            return;
        }
        let Some(sel) = self
            .selection
            .as_ref()
            .filter(|s| s.mode == Mode::Video && s.area_ready())
        else {
            return;
        };
        if video::ffmpeg().is_none() {
            self.notice("Оставь ffmpeg.exe в одной папке со «Срез.exe».");
            return;
        }
        let area = sel.target.offset(sel.desk.x, sel.desk.y);
        let (handle, screen, work) = monitor(Point::new(area.x + area.w / 2, area.y + area.h / 2));
        let region = area.intersect(screen);
        let region = Rect::new(region.x, region.y, region.w & !1, region.h & !1);
        if region.w < 16 || region.h < 16 {
            self.notice("Выдели область записи внутри одного монитора.");
            return;
        }
        let job = video::Job {
            region,
            monitor: screen,
            output: video::output_id(handle as isize),
            fps: sel.fps,
            cursor: self.config.cursor,
            mic: sel.mic,
            sound: sel.sound,
            folder: self.config.folder.clone(),
            temp: self.cache.clone(),
        };
        let bar = self.record_bar_position(handle, work, region);
        self.close_capture();
        unsafe { DwmFlushForCapture() };
        let stop = video::start(job, self.tx.clone());
        self.record = Some(Rec {
            stop,
            started: None,
            stopping: false,
            stop_pressed: false,
            region,
        });
        for (hwnd, shade) in self
            .recording_shades
            .into_iter()
            .zip(capture::recording_shades(desktop(), region))
        {
            if shade.w > 0
                && shade.h > 0
                && unsafe { SetLayeredWindowAttributes(hwnd, 0, 115, LWA_ALPHA) } != 0
            {
                place(hwnd, shade, true);
            }
        }
        if let Some(bar) = bar {
            place(self.recorder, bar, true);
        }
        self.arm();
    }

    fn record_bar_position(&mut self, monitor: HMONITOR, work: Rect, region: Rect) -> Option<Rect> {
        self.bar_scale = fitting_scale(
            monitor_scale(monitor),
            work,
            views::RECORDER_WIDTH,
            views::RECORDER_HEIGHT,
        );
        let s = |x| ui::scale(self.bar_scale, x);
        if let Some(bar) = capture::recording_bar(
            region,
            work,
            (s(views::RECORDER_WIDTH), s(views::RECORDER_HEIGHT)),
            s(8),
        ) {
            return Some(bar);
        }
        for (other, work) in work_areas()
            .into_iter()
            .filter(|(other, _)| *other != monitor)
        {
            let scale = fitting_scale(
                monitor_scale(other),
                work,
                views::RECORDER_WIDTH,
                views::RECORDER_HEIGHT,
            );
            let area = center(
                work,
                ui::scale(scale, views::RECORDER_WIDTH),
                ui::scale(scale, views::RECORDER_HEIGHT),
            );
            let overlap = area.intersect(region);
            if overlap.w == 0 || overlap.h == 0 {
                self.bar_scale = scale;
                return Some(area);
            }
        }
        None
    }

    fn stop_recording(&mut self) {
        if let Some(rec) = self.record.as_mut().filter(|rec| !rec.stopping) {
            rec.stop.store(true, Ordering::Relaxed);
            rec.stopping = true;
            if std::mem::take(&mut rec.stop_pressed) {
                unsafe { ReleaseCapture() };
            }
            self.hide_recording_shades();
                invalidate(self.recorder);
        }
    }

    fn hide_recording_shades(&self) {
        for hwnd in self.recording_shades {
            hide(hwnd);
        }
    }

    fn show_preview(&mut self) {
        if self.preview.is_none() {
            return;
        }
        let (handle, _, work) = monitor(cursor());
        self.preview_scale = fitting_scale(
            monitor_scale(handle),
            work,
            views::PREVIEW_WIDTH,
            views::PREVIEW_HEIGHT,
        );
        let sf = self.preview_scale;
        place(
            self.preview_win,
            center(
                work,
                ui::scale(sf, views::PREVIEW_WIDTH),
                ui::scale(sf, views::PREVIEW_HEIGHT),
            ),
            false,
        );
        foreground(self.preview_win);
    }

    fn open_recording(&mut self, record: Recording) {
        self.generation += 1;
        video::thumbnail(record.path.clone(), 0.0, self.generation, self.tx.clone());
        self.preview = Some(Preview {
            clip: Clip {
                from: 0.,
                to: record.elapsed,
            },
            format: Format::Mp4,
            quality: self.config.mp4_quality,
            record,
            busy: false,
            poster: None,
            poster_pending: true,
            number: self.generation,
            trim_drag: None,
            requested: None,
            status: String::new(),
        });
        self.show_preview();
    }

    fn trim(&mut self, p: Point) {
        let (_, bar) = self.preview_layout();
        if let Some(view) = self.preview.as_mut() {
            let t = timeline_at(bar, p) * view.record.elapsed;
            let minimum = 0.1_f64.min(view.record.elapsed);
            match view.trim_drag {
                Some(true) => {
                    view.clip.to = t.clamp(
                        (view.clip.from + minimum).min(view.record.elapsed),
                        view.record.elapsed,
                    )
                }
                Some(false) => view.clip.from = t.clamp(0., (view.clip.to - minimum).max(0.)),
                None => return,
            }
            view.requested = Some((t.min((view.record.elapsed - 0.1).max(0.)), Instant::now()));
            invalidate(self.preview_win);
            self.arm();
        }
    }

    fn export_clip(&mut self, copy: bool) {
        let Some(view) = self.preview.as_mut().filter(|v| !v.busy) else {
            return;
        };
        let format = view.format;
        let ext = format.extension();
        let path = if copy {
            self.cache.join(format!("{}.{ext}", video::name()))
        } else {
            let default = self.config.folder.join(format!("{}.{ext}", video::name()));
            let Some(path) = save_dialog(self.preview_win, &default, ext) else {
                return;
            };
            path
        };
        if path == view.record.path {
            view.status = "Выбери другое имя, чтобы сохранить исходную запись.".into();
            invalidate(self.preview_win);
            return;
        }
        let untrimmed =
            view.clip.from < 0.005 && (view.clip.to - view.record.elapsed).abs() < 0.005;
        if copy && format == Format::Mp4 && view.quality == Quality::High && untrimmed {
            view.status = match copy_file(self.service, &view.record.path) {
                Ok(()) => "MP4 скопирован".into(),
                Err(e) => e,
            };
            invalidate(self.preview_win);
            return;
        }
        view.busy = true;
        view.status = if format == Format::Gif {
            "Готовим GIF…".into()
        } else {
            "Готовим MP4…".into()
        };
        video::export(
            view.record.path.clone(),
            path,
            view.clip,
            view.profile(),
            format,
            copy,
            self.tx.clone(),
        );
        invalidate(self.preview_win);
        self.arm();
    }

    fn arm(&self) {
        unsafe {
            SetTimer(self.service, 1, 100, None);
        }
    }
    fn tick(&mut self) {
        if self.poll_updates() {
            return;
        }

        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Started => {
                    if let Some(r) = self.record.as_mut() {
                        r.started = Some(Instant::now());
                    }
                }
                Event::Recorded(result) => {
                    if self.record.take().is_some_and(|record| record.stop_pressed) {
                        unsafe { ReleaseCapture() };
                    }
                    self.hide_recording_shades();
                    hide(self.recorder);
                                if self.exiting {
                        self.shutdown();
                        return;
                    }
                    match result {
                        Ok(Some(record)) => self.open_recording(record),
                        Ok(None) => {}
                        Err(err) => self.notice(&err),
                    };
                }
                Event::Poster(id, frame) => {
                    if let Some(view) = self.preview.as_mut().filter(|v| v.number == id) {
                        if frame.is_some() {
                            view.poster = frame;
                        }
                        view.poster_pending = false;
                        invalidate(self.preview_win);
                    }
                }
                Event::Exported(result, copy) => {
                    let status = match result {
                        Ok(path) if copy => match copy_file(self.service, &path) {
                            Ok(()) => format!(
                                "{} скопирован",
                                path.extension()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .to_uppercase()
                            ),
                            Err(err) => err,
                        },
                        Ok(path) => {
                            self.notice(&format!(
                                "Сохранено: {}",
                                path.file_name().unwrap_or_default().to_string_lossy()
                            ));
                            "Файл сохранён".into()
                        }
                        Err(err) => format!("Экспорт не удался. {err}"),
                    };
                    if let Some(view) = self.preview.as_mut() {
                        view.busy = false;
                        view.status = status;
                        invalidate(self.preview_win);
                    }
                    if self.exiting && self.record.is_none() {
                        self.shutdown();
                        return;
                    }
                }
            }
        }
        if self.record.is_some() {
            invalidate(self.recorder);
        }
        if let Some(view) = self.preview.as_mut() {
            if let Some((at, _)) = view
                .requested
                .filter(|(_, when)| when.elapsed() >= Duration::from_millis(170))
            {
                view.requested = None;
                self.generation += 1;
                view.number = self.generation;
                view.poster_pending = true;
                video::thumbnail(view.record.path.clone(), at, view.number, self.tx.clone());
            }
        }
        if self.record.is_none()
            && !self.update.busy()
            && !self
                .preview
                .as_ref()
                .is_some_and(|v| v.busy || v.poster_pending || v.requested.is_some())
        {
            unsafe {
                KillTimer(self.service, 1);
            }
        }
    }

    fn check_update(&mut self, manual: bool) {
        if self.update.busy() {
            return;
        }
        if crate::snipping::installed_folder().is_none() {
            if manual {
                self.settings_status =
                    "Встроенное обновление доступно после установки Среза из EXE.".into();
                invalidate(self.settings);
            }
            return;
        }
        self.manual_update_check = manual;
        self.update = updates::State::Checking;
        updates::check(self.update_tx.clone());
        self.arm();
        invalidate(self.settings);
    }

    fn manual_update(&mut self) {
        if self.update.busy() {
            return;
        }
        let Some(release) = self.update.release().cloned() else {
            self.check_update(true);
            return;
        };
        if self.record.is_some()
            || self.scroll.is_some()
            || self.selection.is_some()
            || self.preview.as_ref().is_some_and(|v| v.busy)
        {
            self.settings_status = "Заверши захват или экспорт, затем запусти обновление.".into();
            self.notice(&self.settings_status);
            invalidate(self.settings);
            return;
        }
        self.settings_status = "Проверяем актуальную версию и скачиваем обновление.".into();
        self.update = updates::State::Downloading(release);
        updates::download(self.update_tx.clone());
        self.arm();
        invalidate(self.settings);
    }

    fn poll_updates(&mut self) -> bool {
        while let Ok(event) = self.update_rx.try_recv() {
            match event {
                updates::Event::Checked(result) => {
                    self.update = match result {
                        Ok(Some(release)) => {
                            if self.announced_update.as_deref() != Some(&release.version) {
                                self.notice(&format!(
                                    "Доступен Срез {}. Обновить можно в настройках Среза.",
                                    release.version
                                ));
                                self.announced_update = Some(release.version.clone());
                            }
                            if self.manual_update_check {
                                self.settings_status = "Обновление готово к загрузке.".into();
                            }
                            updates::State::Available(release)
                        }
                        Ok(None) => {
                            if self.manual_update_check {
                                self.settings_status =
                                    "В публичном канале нет более новой версии.".into();
                            }
                            updates::State::Idle
                        }
                        Err(message) => {
                            if self.manual_update_check {
                                self.settings_status = message;
                            }
                            updates::State::Failed(None)
                        }
                    };
                }
                updates::Event::Ready(result) => {
                    let result = result.and_then(|payload| {
                        let Some(payload) = payload else {
                            return Ok(false);
                        };
                        if self.record.is_some()
                            || self.scroll.is_some()
                            || self.selection.is_some()
                            || self.preview.as_ref().is_some_and(|v| v.busy)
                        {
                            return Err("Сначала заверши захват или экспорт.".into());
                        }
                        payload.start().map(|()| true)
                    });
                    match result {
                        Ok(true) => {
                            self.shutdown();
                            return true;
                        }
                        Ok(false) => {
                            self.settings_status =
                                "В публичном канале нет более новой версии.".into();
                            self.update = updates::State::Idle;
                        }
                        Err(message) => {
                            self.settings_status = message;
                            self.notice(&self.settings_status);
                            self.update = updates::State::Failed(self.update.release().cloned());
                        }
                    }
                }
            }
                invalidate(self.settings);
        }
        false
    }

    fn exit(&mut self) {
        if self.record.is_some() || self.preview.as_ref().is_some_and(|v| v.busy) {
            self.exiting = true;
            self.stop_recording();
            return;
        }
        self.shutdown();
    }
    fn shutdown(&mut self) {
        self.unregister_primary(self.capture_hotkey);
        hotkey::enable(false);
        hotkey::listen(false);
        unsafe {
            UnregisterHotKey(self.service, PIN_HOTKEY);
        }
        unsafe {
            if !self.icon.is_null() {
                DestroyIcon(self.icon);
            }
            PostQuitMessage(0);
        }
    }
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    #[link_name = "DwmFlush"]
    fn DwmFlushForCapture() -> i32;
}
