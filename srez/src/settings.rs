use crate::config::{Config, Hotkey};
use srez_ui::{
    ACCENT, ACCENT_HOVER, Align, Area, Canvas, FIELD, INK, MUTED, PAPER, RULE, TINT, WASH, WHITE,
    Weight,
};
use std::sync::OnceLock;
use tiny_skia::Pixmap;

pub const WIDTH: i32 = 852;
pub const HEIGHT: i32 = 660;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Close,
    Capture,
    Pin,
    Mode,
    Remember,
    Folder,
    Fps,
    Mic,
    Sound,
    Cursor,
    Autorun,
    Snipping,
    SnippingShortcut,
    Update,
}

const CLOSE: Area = Area(783, 32, 38, 38);
const CAPTURE: Area = Area(236, 161, 168, 34);
const PIN: Area = Area(236, 208, 168, 34);
const MODE: Area = Area(236, 255, 168, 34);
const REMEMBER: Area = Area(298, 302, 106, 34);
const FOLDER: Area = Area(458, 153, 340, 62);
const FPS: Area = Area(700, 225, 98, 34);
const MIC: Area = Area(458, 265, 150, 34);
const SOUND: Area = Area(618, 265, 180, 34);
const CURSOR: Area = Area(688, 306, 110, 34);
const AUTORUN: Area = Area(299, 432, 105, 34);
const SHORTCUT: Area = Area(48, 510, 356, 34);
const SNIPPING: Area = Area(458, 491, 340, 34);
const UPDATE: Area = Area(579, 584, 241, 36);

const CONTROLS: &[(Area, Control)] = &[
    (CLOSE, Control::Close),
    (CAPTURE, Control::Capture),
    (PIN, Control::Pin),
    (MODE, Control::Mode),
    (REMEMBER, Control::Remember),
    (FOLDER, Control::Folder),
    (FPS, Control::Fps),
    (MIC, Control::Mic),
    (SOUND, Control::Sound),
    (CURSOR, Control::Cursor),
    (AUTORUN, Control::Autorun),
    (SHORTCUT, Control::SnippingShortcut),
    (SNIPPING, Control::Snipping),
    (UPDATE, Control::Update),
];

pub fn hit(x: i32, y: i32) -> Option<Control> {
    CONTROLS
        .iter()
        .find(|(area, _)| area.contains(x, y))
        .map(|&(_, control)| control)
}

pub struct View<'a> {
    pub config: &'a Config,
    pub capture: Option<Hotkey>,
    pub pin: Option<Hotkey>,
    pub listen: Option<bool>,
    pub hook_ok: bool,
    pub snipping_label: &'a str,
    pub snipping_blocked: bool,
    pub hover: Option<Control>,
    pub status: &'a str,
    pub update: &'a str,
    pub version: &'a str,
}

pub fn render(view: &View<'_>, w: u32, h: u32) -> Option<Pixmap> {
    let mut surface = Canvas::new(w, h, WIDTH, HEIGHT)?;
    let config = view.config;
    let hovered = |control| view.hover == Some(control);
    static ART: OnceLock<Pixmap> = OnceLock::new();
    let art = ART.get_or_init(|| {
        Pixmap::decode_png(include_bytes!("../assets/settings-cover.png")).expect("settings cover")
    });
    surface.picture(Area(32, 24, 64, 64), art);
    surface.text(
        Area(113, 24, 590, 40),
        "Настройки Среза",
        32.,
        Weight::Demi,
        INK,
        Align::Left,
    );
    surface.text(
        Area(115, 64, 592, 22),
        "Захват, запись и горячие клавиши",
        14.,
        Weight::Regular,
        MUTED,
        Align::Left,
    );

    surface.rounded(
        CLOSE,
        11.,
        if hovered(Control::Close) { WASH } else { FIELD },
        Some(RULE),
    );
    surface.line(&[(796., 45.), (808., 57.)], INK, 1.5);
    surface.line(&[(808., 45.), (796., 57.)], INK, 1.5);

    card(&mut surface, Area(24, 105, 394, 251), "Захват");
    card(&mut surface, Area(434, 105, 394, 251), "Запись и файлы");

    for (area, control, title, caption, selected) in [
        (
            CAPTURE,
            Control::Capture,
            "Открыть захват",
            binding(view.capture, view.listen == Some(false)),
            view.listen == Some(false),
        ),
        (
            PIN,
            Control::Pin,
            "Закрепить снимок",
            binding(view.pin, view.listen == Some(true)),
            view.listen == Some(true),
        ),
        (
            MODE,
            Control::Mode,
            "Начальный режим",
            config.default_mode.label().to_owned(),
            false,
        ),
    ] {
        row(&mut surface, 48, 177, area, title);
        pill(&mut surface, area, &caption, selected, hovered(control));
    }
    row(
        &mut surface,
        48,
        247,
        REMEMBER,
        "Запоминать последний режим",
    );
    toggle(
        &mut surface,
        REMEMBER,
        config.remember_mode,
        hovered(Control::Remember),
    );

    let folder_path = config.folder.to_string_lossy();
    let folder_path = surface.shorten_path(folder_path.as_ref(), 228., 12.);
    surface.rounded(
        FOLDER,
        12.,
        if hovered(Control::Folder) {
            WASH
        } else {
            PAPER
        },
        Some(if hovered(Control::Folder) {
            ACCENT
        } else {
            RULE
        }),
    );
    surface.text(
        Area(471, 159, 220, 21),
        "Папка сохранения",
        13.,
        Weight::Medium,
        INK,
        Align::Left,
    );
    surface.text(
        Area(471, 183, 228, 22),
        &folder_path,
        12.,
        Weight::Regular,
        MUTED,
        Align::Left,
    );
    surface.text(
        Area(699, 153, 89, 62),
        "Изменить",
        13.,
        Weight::Demi,
        ACCENT,
        Align::Center,
    );
    row(&mut surface, 458, 226, FPS, "Частота кадров");
    pill(
        &mut surface,
        FPS,
        &format!("{} FPS", config.fps),
        false,
        hovered(Control::Fps),
    );
    pill(
        &mut surface,
        MIC,
        "Микрофон",
        config.mic,
        hovered(Control::Mic),
    );
    pill(
        &mut surface,
        SOUND,
        "Звук системы",
        config.sound,
        hovered(Control::Sound),
    );
    row(&mut surface, 458, 220, CURSOR, "Записывать указатель");
    toggle(
        &mut surface,
        CURSOR,
        config.cursor,
        hovered(Control::Cursor),
    );

    card(&mut surface, Area(24, 372, 804, 188), "Windows");
    surface.line(&[(429., 425.), (429., 539.)], RULE, 1.);
    row(&mut surface, 48, 245, AUTORUN, "Запускать при входе");
    toggle(
        &mut surface,
        AUTORUN,
        config.autorun,
        hovered(Control::Autorun),
    );
    surface.text(
        Area(48, 478, 350, 24),
        "Win + Shift + S",
        14.,
        Weight::Demi,
        INK,
        Align::Left,
    );
    let route = if config.take_snipping_shortcut && view.hook_ok {
        "Срез · вернуть Windows"
    } else if config.take_snipping_shortcut {
        "Ошибка хоткея · вернуть Windows"
    } else {
        "Windows · назначить Срезу"
    };
    pill(
        &mut surface,
        SHORTCUT,
        route,
        false,
        hovered(Control::SnippingShortcut),
    );

    surface.text(
        Area(458, 432, 340, 25),
        "Штатные «Ножницы»",
        14.,
        Weight::Demi,
        INK,
        Align::Left,
    );
    surface.text(
        Area(458, 460, 340, 23),
        view.snipping_label,
        13.,
        Weight::Regular,
        MUTED,
        Align::Left,
    );
    let action = if view.snipping_blocked {
        "Разрешить запуск"
    } else {
        "Отключить запуск"
    };
    pill(
        &mut surface,
        SNIPPING,
        action,
        false,
        hovered(Control::Snipping),
    );

    surface.text(
        Area(32, 585, 526, 36),
        &format!("Срез {} · native.", view.version),
        13.,
        Weight::Demi,
        MUTED,
        Align::Left,
    );
    pill(
        &mut surface,
        UPDATE,
        view.update,
        false,
        hovered(Control::Update),
    );
    if !view.status.is_empty() {
        surface.paragraph(Area(32, 623, 782, 36), view.status, 12., MUTED);
    }

    Some(surface.finish())
}

fn binding(key: Option<Hotkey>, listen: bool) -> String {
    if listen {
        "Нажми сочетание…".into()
    } else {
        key.map_or_else(|| "Назначить".into(), Hotkey::label)
    }
}

fn card(surface: &mut Canvas, area: Area, title: &str) {
    surface.rounded(area, 20., FIELD, Some(RULE));
    surface.text(
        Area(area.0 + 24, area.1 + 11, area.2 - 48, 34),
        title,
        18.,
        Weight::Demi,
        INK,
        Align::Left,
    );
}

fn row(surface: &mut Canvas, x: i32, w: i32, area: Area, title: &str) {
    surface.text(
        Area(x, area.1, w, area.3),
        title,
        13.5,
        Weight::Medium,
        INK,
        Align::Left,
    );
}

fn pill(surface: &mut Canvas, area: Area, text: &str, selected: bool, hover: bool) {
    surface.rounded(
        area,
        10.,
        if selected {
            TINT
        } else if hover {
            WASH
        } else {
            PAPER
        },
        Some(if hover || selected { ACCENT } else { RULE }),
    );
    let inner = Area(area.0 + 7, area.1, area.2 - 14, area.3);
    surface.text(
        inner,
        text,
        12.5,
        Weight::Medium,
        if selected { ACCENT } else { INK },
        Align::Center,
    );
}

fn toggle(surface: &mut Canvas, area: Area, active: bool, hover: bool) {
    let x = area.0 + area.2 - 42;
    let y = area.1 + (area.3 - 22) / 2;
    surface.rounded(
        Area(x, y, 42, 22),
        11.,
        if active {
            if hover { ACCENT_HOVER } else { ACCENT }
        } else if hover {
            RULE
        } else {
            WASH
        },
        Some(if active { ACCENT } else { RULE }),
    );
    surface.rounded(
        Area(x + if active { 23 } else { 4 }, y + 3, 16, 16),
        8.,
        WHITE,
        None,
    );
    surface.text(
        Area(area.0, area.1, area.2 - 52, area.3),
        if active { "Вкл." } else { "Выкл." },
        12.,
        Weight::Medium,
        MUTED,
        Align::Center,
    );
}

#[cfg(not(windows))]
pub fn preview(path: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    let config = Config {
        folder: r"C:\Users\User\Videos\Срез".into(),
        autorun: true,
        ..Config::default()
    };
    let view = View {
        config: &config,
        capture: Some(config.capture),
        pin: config.pin,
        listen: None,
        hook_ok: true,
        snipping_label: "Запрет запуска не задан",
        snipping_blocked: false,
        hover: None,
        status: "",
        update: "Проверить обновления",
        version: env!("CARGO_PKG_VERSION"),
    };
    let pixmap = render(&view, WIDTH as u32 * 3 / 2, HEIGHT as u32 * 3 / 2)
        .ok_or("could not render settings")?;
    pixmap.save_png(path)?;
    Ok(())
}
