use crate::config::{Config, Hotkey, Mode};
use srez_ui::{Align, Area, Canvas, Weight};
use std::sync::OnceLock;
use tiny_skia::Pixmap;

pub const WIDTH: i32 = 672;
pub const HEIGHT: i32 = 485;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    Capture,
    Video,
    Windows,
}

const SECTIONS: &[(Section, &str, Area)] = &[
    (Section::Capture, "Захват", Area(28, 66, 94, 40)),
    (Section::Video, "Запись", Area(129, 66, 94, 40)),
    (Section::Windows, "Windows", Area(230, 66, 94, 40)),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Close,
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
}

const CLOSE: Area = Area(614, 14, 33, 32);
const UPDATE: Area = Area(446, 410, 201, 34);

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
    fn controls(self) -> &'static [Setting] {
        match self {
            Self::Capture => CAPTURE,
            Self::Video => VIDEO,
            Self::Windows => WINDOWS,
        }
    }
}

fn row(index: usize) -> Area {
    Area(28, 125 + index as i32 * 51, 616, 51)
}

fn mode_choice(area: Area, index: usize) -> Area {
    Area(
        area.0 + area.2 - 336 + index as i32 * 84,
        area.1 + 9,
        80,
        33,
    )
}

fn fps_choice(area: Area, index: usize) -> Area {
    Area(
        area.0 + area.2 - 164 + index as i32 * 82,
        area.1 + 9,
        78,
        33,
    )
}

pub fn hit(section: Section, x: i32, y: i32) -> Option<Control> {
    let fixed = [(CLOSE, Control::Close), (UPDATE, Control::Update)]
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
            | Self::Tab(_)
            | Self::Update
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
    surface.picture(Area(25, 10, 44, 44), art);
    text(
        &mut surface,
        Area(75, 0, 495, 63),
        "Настройки Среза",
        20.,
        Weight::Demi,
        colors.ink,
    );
    if hovered(Control::Close) {
        surface.rounded(CLOSE, 6., colors.wash, None);
    }
    surface.line(&[(625., 24.), (636., 35.)], colors.muted, 1.4);
    surface.line(&[(636., 24.), (625., 35.)], colors.muted, 1.4);

    surface.line(&[(28., 106.), (644., 106.)], colors.rule, 1.);
    for &(section, title, area) in SECTIONS {
        let active = section == view.section;
        if active {
            surface.rounded(Area(area.0, area.1, area.2, 33), 6., colors.tint, None);
        } else if hovered(Control::Tab(section)) {
            surface.rounded(Area(area.0, area.1, area.2, 33), 6., colors.wash, None);
        }
        surface.text(
            Area(area.0, area.1, area.2, 33),
            title,
            13.,
            if active {
                Weight::Demi
            } else {
                Weight::Regular
            },
            if active { colors.accent } else { colors.muted },
            Align::Center,
        );
        if active {
            surface.rounded(
                Area(area.0 + 4, area.1 + 8, 3, 16),
                1.5,
                colors.accent,
                None,
            );
        }
    }

    for (index, &setting) in view.section.controls().iter().enumerate() {
        let area = row(index);
        let Area(x, y, w, h) = area;
        match setting {
            Setting::Mode => {
                text(
                    &mut surface,
                    Area(x, y, 250, h),
                    "Начальный режим",
                    14.,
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
                    Area(x, y, 250, h),
                    "Частота кадров",
                    14.,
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
                Area(x + 2, y + 3, 428, 24),
                heading,
                14.,
                Weight::Medium,
                colors.ink,
            );
            let detail = surface.shorten_path(detail, 423., 12.);
            text(
                &mut surface,
                Area(x + 2, y + 25, 428, 20),
                &detail,
                12.,
                Weight::Regular,
                colors.muted,
            );
        } else {
            text(
                &mut surface,
                Area(x + 2, y, 428, h),
                heading,
                14.,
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
                let left = x + w - 48;
                surface.rounded(
                    Area(left, y + 14, 44, 22),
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
                    Area(left + if active { 25 } else { 3 }, y + 17, 16, 16),
                    8.,
                    if active { colors.white } else { colors.muted },
                    None,
                );
            }
        }
    }

    surface.rounded(Area(0, 400, WIDTH, 85), 0., colors.field, None);
    surface.line(&[(0., 400.), (672., 400.)], colors.rule, 1.);
    text(
        &mut surface,
        Area(28, 410, 388, 34),
        &format!("Срез {} · native.", view.version),
        12.,
        Weight::Medium,
        colors.muted,
    );
    button(
        &mut surface,
        UPDATE,
        view.update,
        hovered(Control::Update),
        false,
    );
    if !view.status.is_empty() {
        surface.paragraph(Area(28, 447, 615, 36), view.status, 12., colors.muted);
    }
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
            active.then_some(colors.accent),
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
