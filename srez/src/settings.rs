use crate::config::{Config, Hotkey, Mode};
use srez_ui::{Align, Area, Canvas, Weight};
use std::sync::OnceLock;
use tiny_skia::Pixmap;

pub const WIDTH: i32 = 764;
pub const HEIGHT: i32 = 440;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    Capture,
    Video,
    Windows,
}

const SECTIONS: &[(Section, &str, Area)] = &[
    (Section::Capture, "Захват", Area(10, 87, 154, 36)),
    (Section::Video, "Запись", Area(10, 127, 154, 36)),
    (Section::Windows, "Windows", Area(10, 167, 154, 36)),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Close,
    History,
    Tab(Section),
    Capture,
    Pin,
    ChooseMode(Mode),
    Remember,
    Folder,
    ChooseFps(u32),
    Mic,
    Sound,
    Cursor,
    Autorun,
    Snipping,
    SnippingShortcut,
    Update,
    Exit,
}

const CLOSE: Area = Area(718, 6, 34, 32);
const UPDATE: Area = Area(548, 395, 196, 32);

const MODES: &[Mode] = &[Mode::Shot, Mode::Edit, Mode::Video, Mode::Scroll];
const RATES: &[u32] = &[30, 60];

#[derive(Clone, Copy)]
enum Setting {
    Control(Control),
    Mode,
    Fps,
}

const CAPTURE: &[Setting] = &[
    Setting::Control(Control::Capture),
    Setting::Control(Control::Pin),
    Setting::Mode,
    Setting::Control(Control::Remember),
];
const VIDEO: &[Setting] = &[
    Setting::Control(Control::Folder),
    Setting::Fps,
    Setting::Control(Control::Mic),
    Setting::Control(Control::Sound),
    Setting::Control(Control::Cursor),
];
const WINDOWS: &[Setting] = &[
    Setting::Control(Control::Autorun),
    Setting::Control(Control::SnippingShortcut),
    Setting::Control(Control::Snipping),
];

impl Section {
    pub fn next(self, reverse: bool) -> Self {
        let i = SECTIONS.iter().position(|v| v.0 == self).unwrap();
        SECTIONS[(i + if reverse { SECTIONS.len() - 1 } else { 1 }) % SECTIONS.len()].0
    }
    fn controls(self) -> &'static [Setting] {
        match self {
            Self::Capture => CAPTURE,
            Self::Video => VIDEO,
            Self::Windows => WINDOWS,
        }
    }
}

fn row(index: usize) -> Area {
    Area(196, 107 + index as i32 * 54, 546, 54)
}

fn mode_choice(area: Area, index: usize) -> Area {
    Area(
        area.0 + area.2 - 336 + index as i32 * 84,
        area.1 + 11,
        80,
        33,
    )
}

fn fps_choice(area: Area, index: usize) -> Area {
    Area(
        area.0 + area.2 - 164 + index as i32 * 82,
        area.1 + 11,
        78,
        33,
    )
}

const HISTORY: Area = Area(10, 330, 154, 36);
/// Srez has no icon in the notification area; this is where it is closed for good.
const EXIT: Area = Area(10, 394, 154, 36);

pub fn hit(section: Section, clip: bool, x: i32, y: i32) -> Option<Control> {
    if clip && HISTORY.contains(x, y) {
        return Some(Control::History);
    }
    let fixed = [
        (CLOSE, Control::Close),
        (UPDATE, Control::Update),
        (EXIT, Control::Exit),
    ]
        .into_iter()
        .chain(
            SECTIONS
                .iter()
                .map(|&(tab, _, area)| (area, Control::Tab(tab))),
        )
        .find_map(|(area, control)| area.contains(x, y).then_some(control));
    fixed.or_else(|| {
        let (index, setting) = section
            .controls()
            .iter()
            .enumerate()
            .find(|(index, _)| row(*index).contains(x, y))?;
        let area = row(index);
        match *setting {
            Setting::Control(control) => Some(control),
            Setting::Mode => MODES.iter().enumerate().find_map(|(i, &mode)| {
                mode_choice(area, i)
                    .contains(x, y)
                    .then_some(Control::ChooseMode(mode))
            }),
            Setting::Fps => RATES.iter().enumerate().find_map(|(i, &fps)| {
                fps_choice(area, i)
                    .contains(x, y)
                    .then_some(Control::ChooseFps(fps))
            }),
        }
    })
}

pub struct View<'a> {
    pub section: Section,
    pub clip: bool,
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

enum Value<'a> {
    Switch(bool),
    Button(std::borrow::Cow<'a, str>),
}

impl Control {
    fn content<'a>(self, view: &'a View<'_>) -> (&'static str, Option<&'a str>, Value<'a>) {
        use Value::{Button, Switch};
        let button = |label: &'static str| Button(label.into());
        let config = view.config;
        match self {
            Self::Capture => (
                "Открыть захват",
                None,
                Button(binding(view.capture, view.listen == Some(false)).into()),
            ),
            Self::Pin => (
                "Закрепить последний снимок",
                None,
                Button(binding(view.pin, view.listen == Some(true)).into()),
            ),
            Self::Remember => (
                "Запоминать последний режим",
                None,
                Switch(config.remember_mode),
            ),
            Self::Folder => (
                "Папка сохранения",
                config.folder.to_str(),
                button("Изменить"),
            ),
            Self::Mic => ("Записывать микрофон", None, Switch(config.mic)),
            Self::Sound => ("Записывать звук системы", None, Switch(config.sound)),
            Self::Cursor => ("Записывать указатель", None, Switch(config.cursor)),
            Self::Autorun => ("Запускать Срез при входе", None, Switch(config.autorun)),
            Self::SnippingShortcut => (
                "Win + Shift + S",
                Some(if !config.take_snipping_shortcut {
                    "Открывает штатные «Ножницы»"
                } else if view.hook_ok {
                    "Открывает Срез"
                } else {
                    "Срезу не удалось занять сочетание"
                }),
                button(if config.take_snipping_shortcut {
                    "Вернуть Windows"
                } else {
                    "Назначить Срезу"
                }),
            ),
            Self::Snipping => (
                "Штатные «Ножницы»",
                Some(view.snipping_label),
                button(if view.snipping_blocked {
                    "Разрешить запуск"
                } else {
                    "Отключить запуск"
                }),
            ),
            Self::Close
            | Self::History
            | Self::Tab(_)
            | Self::Update
            | Self::Exit
            | Self::ChooseMode(_)
            | Self::ChooseFps(_) => unreachable!("not a setting row"),
        }
    }
}

fn binding(key: Option<Hotkey>, listen: bool) -> String {
    if listen {
        "Нажми сочетание…".into()
    } else {
        key.map_or_else(|| "Назначить".into(), Hotkey::label)
    }
}

pub fn render(view: &View<'_>, w: u32, h: u32) -> Option<Pixmap> {
    let mut surface = Canvas::new(w, h, WIDTH, HEIGHT)?;
    let colors = surface.palette;
    let hovered = |control| view.hover == Some(control);
    static LIGHT: OnceLock<Pixmap> = OnceLock::new();
    static DARK: OnceLock<Pixmap> = OnceLock::new();
    let art = if colors.paper == srez_ui::DARK.paper {
        DARK.get_or_init(|| Canvas::brand_mark(include_bytes!("../assets/settings-cover-dark.png")))
    } else {
        LIGHT.get_or_init(|| Canvas::brand_mark(include_bytes!("../assets/settings-cover.png")))
    };
    surface.rounded(Area(0, 0, WIDTH, 44), 0., colors.field, None);
    surface.rounded(Area(0, 44, 174, 338), 0., colors.field, None);
    surface.line(&[(174., 44.), (174., 382.)], colors.rule, 1.);
    surface.line(&[(0., 44.), (WIDTH as f32, 44.)], colors.rule, 1.);
    surface.picture(Area(12, 7, 30, 30), art);
    text(
        &mut surface,
        Area(46, 0, 55, 44),
        "Срез",
        15.,
        Weight::Demi,
        colors.ink,
    );
    text(
        &mut surface,
        Area(99, 1, 160, 43),
        "Настройки",
        13.,
        Weight::Regular,
        colors.muted,
    );
    if hovered(Control::Close) {
        surface.rounded(CLOSE, 6., colors.danger_wash, None);
    }
    let ink = if hovered(Control::Close) {
        colors.danger
    } else {
        colors.ink
    };
    surface.line(&[(730., 17.), (740., 27.)], ink, 1.3);
    surface.line(&[(740., 17.), (730., 27.)], ink, 1.3);
    text(
        &mut surface,
        Area(21, 54, 130, 30),
        "Разделы",
        12.,
        Weight::Regular,
        colors.muted,
    );
    let dark = colors.paper == srez_ui::DARK.paper;
    let blue = if dark {
        (125, 186, 255)
    } else {
        (55, 109, 175)
    };
    let violet = if dark {
        (188, 162, 255)
    } else {
        (119, 78, 196)
    };
    let green = if dark {
        (102, 211, 183)
    } else {
        (20, 131, 112)
    };
    for &(section, title, area) in SECTIONS {
        let active = section == view.section;
        if active || hovered(Control::Tab(section)) {
            surface.rounded(
                area,
                6.,
                if active { colors.tint } else { colors.paper },
                None,
            );
        }
        let y = area.1 + 10;
        let f = y as f32;
        match section {
            Section::Capture => {
                for (x, a, dx, dy) in [
                    (22., f + 1., 4., 4.),
                    (36., f + 1., -4., 4.),
                    (22., f + 15., 4., -4.),
                    (36., f + 15., -4., -4.),
                ] {
                    surface.line(&[(x + dx, a), (x, a), (x, a + dy)], blue, 1.4);
                }
                surface.rounded(Area(26, y + 5, 6, 6), 3., blue, None);
            }
            Section::Video => {
                surface.rounded(
                    Area(21, y + 3, 11, 10),
                    2.,
                    if active {
                        colors.tint
                    } else if hovered(Control::Tab(section)) {
                        colors.paper
                    } else {
                        colors.field
                    },
                    Some(violet),
                );
                surface.line(
                    &[(32., f + 6.), (37., f + 3.), (37., f + 13.), (32., f + 10.)],
                    violet,
                    1.25,
                );
            }
            Section::Windows => {
                for dx in [0, 8] {
                    for dy in [0, 8] {
                        surface.rounded(Area(22 + dx, y + 1 + dy, 6, 6), 0.7, green, None);
                    }
                }
            }
        }
        text(
            &mut surface,
            Area(49, area.1, 110, 36),
            title,
            13.,
            if active {
                Weight::Medium
            } else {
                Weight::Regular
            },
            colors.ink,
        );
    }
    if hovered(Control::Exit) {
        surface.rounded(EXIT, 6., colors.paper, None);
    }
    text(
        &mut surface,
        Area(20, EXIT.1, 134, 36),
        "Выйти из Среза",
        13.,
        Weight::Regular,
        colors.muted,
    );
    if view.clip {
        if hovered(Control::History) {
            surface.rounded(HISTORY, 6., colors.paper, None);
        }
        surface.line(&[(20., 315.), (154., 315.)], colors.rule, 1.);
        surface.rounded(Area(23, 342, 12, 14), 2., colors.field, Some(blue));
        surface.rounded(Area(26, 340, 6, 4), 1.5, colors.field, Some(blue));
        text(
            &mut surface,
            Area(49, 330, 92, 36),
            "История Clip",
            13.,
            Weight::Regular,
            colors.ink,
        );
        surface.line(&[(141., 352.), (149., 344.)], colors.muted, 1.2);
        surface.line(
            &[(142., 344.), (149., 344.), (149., 351.)],
            colors.muted,
            1.2,
        );
    }
    let title = match view.section {
        Section::Capture => "Захват экрана",
        Section::Video => "Запись видео",
        Section::Windows => "Интеграция с Windows",
    };
    text(
        &mut surface,
        Area(198, 53, 420, 48),
        title,
        18.,
        Weight::Demi,
        colors.ink,
    );
    surface.line(&[(196., 107.), (742., 107.)], colors.rule, 1.);
    for (index, &setting) in view.section.controls().iter().enumerate() {
        let area = row(index);
        let Area(x, y, w, h) = area;
        match setting {
            Setting::Mode => {
                text(
                    &mut surface,
                    Area(x + 2, y, 196, h),
                    "Начальный режим",
                    13.,
                    Weight::Medium,
                    colors.ink,
                );
                for (i, &mode) in MODES.iter().enumerate() {
                    choice(
                        &mut surface,
                        mode_choice(area, i),
                        mode.label(),
                        view.config.default_mode == mode,
                        hovered(Control::ChooseMode(mode)),
                    );
                }
            }
            Setting::Fps => {
                text(
                    &mut surface,
                    Area(x + 2, y, 196, h),
                    "Частота кадров",
                    13.,
                    Weight::Medium,
                    colors.ink,
                );
                for (i, &fps) in RATES.iter().enumerate() {
                    choice(
                        &mut surface,
                        fps_choice(area, i),
                        &format!("{fps} FPS"),
                        view.config.fps == fps,
                        hovered(Control::ChooseFps(fps)),
                    );
                }
            }
            Setting::Control(_) => {}
        }
        let Setting::Control(control) = setting else {
            surface.line(
                &[(x as f32, (y + h) as f32), ((x + w) as f32, (y + h) as f32)],
                colors.rule,
                1.,
            );
            continue;
        };
        let (heading, detail, value) = control.content(view);
        let over = hovered(control);
        if over {
            surface.rounded(area, 6., colors.field, None);
        }
        surface.line(
            &[(x as f32, (y + h) as f32), ((x + w) as f32, (y + h) as f32)],
            colors.rule,
            1.,
        );
        if let Some(detail) = detail {
            text(
                &mut surface,
                Area(x + 2, y + 3, 350, 24),
                heading,
                13.,
                Weight::Medium,
                colors.ink,
            );
            let detail = surface.shorten_path(detail, 345., 12.);
            text(
                &mut surface,
                Area(x + 2, y + 25, 350, 20),
                &detail,
                12.,
                Weight::Regular,
                colors.muted,
            );
        } else {
            text(
                &mut surface,
                Area(x + 2, y, 350, h),
                heading,
                13.,
                Weight::Medium,
                colors.ink,
            );
        }
        match value {
            Value::Button(label) => {
                let area = Area(x + w - 178, y + 9, 176, 33);
                button(
                    &mut surface,
                    area,
                    &label,
                    over,
                    control == Control::Capture && view.listen == Some(false)
                        || control == Control::Pin && view.listen == Some(true),
                );
            }
            Value::Switch(active) => {
                let left = x + w - 40;
                surface.rounded(
                    Area(left, y + 17, 36, 20),
                    11.,
                    if active {
                        colors.accent
                    } else if over {
                        colors.wash
                    } else {
                        colors.paper
                    },
                    (!active).then_some(colors.muted),
                );
                surface.rounded(
                    Area(left + if active { 19 } else { 3 }, y + 20, 14, 14),
                    8.,
                    if active { colors.white } else { colors.muted },
                    None,
                );
            }
        }
    }

    surface.rounded(Area(0, 382, WIDTH, 58), 0., colors.field, None);
    surface.line(&[(0., 382.), (WIDTH as f32, 382.)], colors.rule, 1.);
    if view.status.is_empty() {
        text(
            &mut surface,
            Area(21, 382, 147, 58),
            &format!("Срез {}", view.version),
            12.,
            Weight::Regular,
            colors.muted,
        );
        text(
            &mut surface,
            Area(198, 382, 345, 58),
            "Ctrl + Tab    Сменить раздел",
            12.,
            Weight::Regular,
            colors.muted,
        );
    } else {
        surface.paragraph(Area(20, 387, 515, 48), view.status, 12., colors.muted);
    }
    button(
        &mut surface,
        UPDATE,
        view.update,
        hovered(Control::Update),
        false,
    );
    Some(surface.finish())
}

fn text(
    surface: &mut Canvas,
    area: Area,
    label: &str,
    size: f32,
    weight: Weight,
    color: srez_ui::Rgb,
) {
    surface.text(area, label, size, weight, color, Align::Left);
}

fn choice(surface: &mut Canvas, area: Area, label: &str, active: bool, hover: bool) {
    let colors = surface.palette;
    if active || hover {
        surface.rounded(
            area,
            6.,
            if active { colors.tint } else { colors.wash },
            None,
        );
    }
    surface.text(
        area,
        label,
        12.,
        if active { Weight::Demi } else { Weight::Medium },
        colors.ink,
        Align::Center,
    );
}

fn button(surface: &mut Canvas, area: Area, label: &str, over: bool, active: bool) {
    let colors = surface.palette;
    surface.rounded(
        area,
        6.,
        if active {
            colors.tint
        } else if over {
            colors.wash
        } else {
            colors.paper
        },
        Some(if active || over {
            colors.accent
        } else {
            colors.rule
        }),
    );
    surface.text(
        area,
        label,
        13.,
        Weight::Medium,
        if active || over {
            colors.accent
        } else {
            colors.ink
        },
        Align::Center,
    );
}

#[cfg(not(windows))]
pub fn preview(path: &std::path::Path, section: Section) -> Result<(), Box<dyn std::error::Error>> {
    let config = Config {
        folder: r"C:\Users\User\Videos\Срез".into(),
        autorun: true,
        ..Config::default()
    };
    let view = View {
        section,
        clip: true,
        config: &config,
        capture: Some(config.capture),
        pin: config.pin,
        listen: None,
        hook_ok: true,
        snipping_label: "Запуск разрешён",
        snipping_blocked: false,
        hover: None,
        status: "",
        update: "Проверить обновления",
        version: env!("CARGO_PKG_VERSION"),
    };
    let scale = std::env::var("SREZ_PREVIEW_SCALE")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|value| matches!(value, 100 | 125 | 150 | 200))
        .unwrap_or(150);
    let pixmap = render(
        &view,
        WIDTH as u32 * scale / 100,
        HEIGHT as u32 * scale / 100,
    )
    .ok_or("could not render settings")?;
    pixmap.save_png(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_and_control_hit_targets() {
        for &(tab, _, Area(x, y, w, h)) in SECTIONS {
            assert!(hit(tab, false, x + w / 2, y + h / 2) == Some(Control::Tab(tab)));
            assert!(tab.next(false).next(true) == tab);
            assert!(hit(tab, true, 25, 349) == Some(Control::History));
            assert!(hit(tab, false, 25, 410) == Some(Control::Exit));
            assert!(hit(tab, false, 25, 349).is_none());
            for (i, &item) in tab.controls().iter().enumerate() {
                let a = row(i);
                match item {
                    Setting::Mode => {
                        for (k, &m) in MODES.iter().enumerate() {
                            assert!(
                                hit(tab, false, mode_choice(a, k).0 + 4, a.1 + 20)
                                    == Some(Control::ChooseMode(m))
                            );
                        }
                    }
                    Setting::Fps => {
                        for (k, &fps) in RATES.iter().enumerate() {
                            assert!(
                                hit(tab, false, fps_choice(a, k).0 + 4, a.1 + 20)
                                    == Some(Control::ChooseFps(fps))
                            );
                        }
                    }
                    Setting::Control(c) => {
                        assert!(hit(tab, false, a.0 + a.2 - 15, a.1 + 25) == Some(c))
                    }
                }
            }
        }
    }

    #[test]
    fn long_paths_keep_the_drive_and_filename() {
        let canvas = Canvas::new(672, 485, WIDTH, HEIGHT).unwrap();
        let path = format!("C:/{}чек №2.pdf", "Вложения/".repeat(3000));
        let short = canvas.shorten_path(&path, 220., 13.);
        assert!(short.starts_with("C:/…"));
        assert!(short.ends_with("чек №2.pdf"));
        assert_eq!(canvas.shorten_path("C:/я", 220., 13.), "C:/я");
        assert_eq!(canvas.shorten_path("C:/я", 0., 13.), "");
    }
}
