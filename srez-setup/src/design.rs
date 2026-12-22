#![cfg_attr(not(windows), allow(dead_code))]

use srez_ui::{Align, Area, Canvas, Weight};
use std::sync::OnceLock;
use tiny_skia::Pixmap;

pub const WIDTH: i32 = 518;
pub const HEIGHT: i32 = 404;

const CLOSE: Area = Area(471, 9, 32, 32);
const FIELD_AREA: Area = Area(24, 126, 470, 40);
const DESKTOP: Area = Area(24, 187, 470, 36);
const START: Area = Area(24, 223, 470, 36);
const NATIVE: Area = Area(24, 259, 470, 36);
const PRIMARY: Area = Area(350, 343, 144, 39);
const SECONDARY: Area = Area(24, 343, 178, 39);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Close,
    Folder,
    Desktop,
    Start,
    CaptureShortcut,
    Install,
    Launch,
    Back,
    Log,
    Manage,
}

pub struct Hit {
    pub area: Area,
    pub action: Action,
}
impl Hit {
    fn new(area: Area, action: Action) -> Self {
        Self { area, action }
    }
}

pub enum Page<'a> {
    Options {
        folder: &'a str,
        updating: bool,
        desktop: bool,
        startup: bool,
        take_snipping_shortcut: bool,
    },
    Installing {
        seconds: f64,
        updating: bool,
    },
    Done {
        note: Option<&'a str>,
        existed: bool,
        updated: bool,
    },
    Failed {
        message: &'a str,
        log: bool,
    },
}

impl Page<'_> {
    pub fn controls(&self) -> Vec<Hit> {
        let control = Hit::new;
        match self {
            Self::Options { updating, .. } => {
                let mut out = Vec::new();
                if !updating {
                    out.extend([
                        control(FIELD_AREA, Action::Folder),
                        control(DESKTOP, Action::Desktop),
                        control(START, Action::Start),
                        control(NATIVE, Action::CaptureShortcut),
                    ]);
                }
                out.extend([
                    control(PRIMARY, Action::Install),
                    control(CLOSE, Action::Close),
                ]);
                out
            }
            Self::Installing { .. } => Vec::new(),
            Self::Done { .. } => vec![
                control(PRIMARY, Action::Launch),
                control(SECONDARY, Action::Manage),
                control(CLOSE, Action::Close),
            ],
            Self::Failed { log, .. } => {
                let mut out = vec![control(PRIMARY, Action::Back)];
                if *log {
                    out.push(control(SECONDARY, Action::Log));
                }
                out.push(control(CLOSE, Action::Close));
                out
            }
        }
    }

    pub fn default_action(&self) -> Option<Action> {
        match self {
            Self::Options { .. } => Some(Action::Install),
            Self::Installing { .. } => None,
            Self::Done { .. } => Some(Action::Launch),
            Self::Failed { .. } => Some(Action::Back),
        }
    }
}

fn cover(dark: bool) -> &'static Pixmap {
    static LIGHT: OnceLock<Pixmap> = OnceLock::new();
    static DARK: OnceLock<Pixmap> = OnceLock::new();
    if dark {
        DARK.get_or_init(|| Canvas::brand_mark(include_bytes!("../assets/cover-dark.png")))
    } else {
        LIGHT.get_or_init(|| Canvas::brand_mark(include_bytes!("../assets/cover.png")))
    }
}

pub fn render(
    page: &Page<'_>,
    width: u32,
    height: u32,
    hover: Option<Action>,
    focus: Option<Action>,
) -> Option<Pixmap> {
    let mut surface = Canvas::new(width, height, WIDTH, HEIGHT)?;
    let colors = surface.palette;
    let control = Control { hover, focus };
    let installing = matches!(page, Page::Installing { .. });
    surface.picture(
        Area(24, 8, 34, 34),
        cover(colors.paper == srez_ui::DARK.paper),
    );
    text(
        &mut surface,
        Area(64, 0, 164, 50),
        "Срез",
        14.,
        Weight::Demi,
        colors.ink,
    );
    surface.line(&[(24., 50.), (494., 50.)], colors.rule, 1.);
    if !installing {
        if control.active(Action::Close) {
            surface.rounded(
                CLOSE,
                5.,
                colors.wash,
                (focus == Some(Action::Close)).then_some(colors.accent),
            );
        }
        surface.line(&[(482., 20.), (492., 30.)], colors.muted, 1.4);
        surface.line(&[(492., 20.), (482., 30.)], colors.muted, 1.4);
    }

    let heading = match page {
        Page::Options { updating: true, .. } => "Обновление Среза",
        Page::Options { .. } => "Установка Среза",
        Page::Installing { updating: true, .. } => "Обновляем Срез",
        Page::Installing { .. } => "Устанавливаем Срез",
        Page::Done { existed: true, .. } => "Срез уже установлен",
        Page::Done { updated: true, .. } => "Срез обновлён",
        Page::Done { .. } => "Срез установлен",
        Page::Failed { .. } => "Установка прервалась",
    };
    text(
        &mut surface,
        Area(24, 57, 470, 39),
        heading,
        25.,
        Weight::Demi,
        colors.ink,
    );
    surface.rounded(Area(0, 325, WIDTH, 79), 0., colors.field, None);
    surface.line(&[(0., 325.), (518., 325.)], colors.rule, 1.);

    match page {
        Page::Options {
            folder,
            updating,
            desktop,
            startup,
            take_snipping_shortcut,
        } => {
            text(
                &mut surface,
                Area(24, 102, 470, 22),
                "Папка установки",
                13.,
                Weight::Demi,
                colors.ink,
            );
            let folder_active = control.active(Action::Folder);
            surface.rounded(
                FIELD_AREA,
                8.,
                if folder_active { colors.field } else { colors.paper },
                Some(if folder_active { colors.accent } else { colors.rule }),
            );
            let limit = if *updating { 435. } else { 350. };
            let path = surface.shorten_path(folder, limit, 13.);
            text(
                &mut surface,
                Area(36, 126, limit as i32, 40),
                &path,
                13.,
                Weight::Regular,
                colors.ink,
            );
            if !updating {
                surface.text(
                    Area(384, 126, 109, 40),
                    "Изменить",
                    13.,
                    Weight::Demi,
                    colors.accent,
                    Align::Center,
                );
                option(
                    &mut surface,
                    DESKTOP,
                    "Создать ярлык на рабочем столе",
                    *desktop,
                    Action::Desktop,
                    &control,
                );
                option(
                    &mut surface,
                    START,
                    "Запускать при входе в Windows",
                    *startup,
                    Action::Start,
                    &control,
                );
            }
            if *updating {
                surface.paragraph(Area(25, 187, 456, 58), "Закрой Срез в трее перед продолжением. Настройки и папка установки сохранятся.", 13., colors.muted);
            }
            if !*updating {
                option(
                    &mut surface,
                    NATIVE,
                    "Открывать Срез по Win + Shift + S",
                    *take_snipping_shortcut,
                    Action::CaptureShortcut,
                    &control,
                );
                text(
                    &mut surface,
                    Area(50, 296, 444, 21),
                    "Если не включать, захват Среза открывается по Ctrl + Shift + F8.",
                    12.,
                    Weight::Regular,
                    colors.muted,
                );
            }
            text(
                &mut surface,
                SECONDARY,
                "Для текущего пользователя",
                12.,
                Weight::Regular,
                colors.muted,
            );
            button(
                &mut surface,
                PRIMARY,
                if *updating {
                    "Обновить"
                } else {
                    "Установить"
                },
                true,
                Action::Install,
                &control,
            );
        }
        Page::Installing { seconds, .. } => {
            text(
                &mut surface,
                Area(24, 106, 470, 26),
                "Windows копирует файлы приложения.",
                13.,
                Weight::Regular,
                colors.muted,
            );
            surface.rounded(Area(24, 148, 470, 3), 1.5, colors.wash, None);
            let position = (174. * (1. - (seconds * 3.).cos())) as i32;
            surface.rounded(Area(24 + position, 148, 122, 3), 1.5, colors.accent, None);
        }
        Page::Done { note, .. } => {
            let detail = note.unwrap_or(
                "Значок Среза появится в трее. Через него можно открыть захват и настройки.",
            );
            surface.paragraph(Area(24, 108, 465, 104), detail, 14., colors.muted);
            button(
                &mut surface,
                SECONDARY,
                "Приложения Windows",
                false,
                Action::Manage,
                &control,
            );
            button(
                &mut surface,
                PRIMARY,
                "Открыть Срез",
                true,
                Action::Launch,
                &control,
            );
        }
        Page::Failed { message, log } => {
            let error = colors.danger;
            surface.rounded(Area(24, 108, 470, 169), 10., colors.danger_wash, None);
            surface.paragraph(Area(39, 121, 438, 143), message, 14., error);
            if *log {
                button(
                    &mut surface,
                    SECONDARY,
                    "Открыть журнал",
                    false,
                    Action::Log,
                    &control,
                );
            }
            button(&mut surface, PRIMARY, "Назад", true, Action::Back, &control);
        }
    }
    Some(surface.finish())
}

struct Control {
    hover: Option<Action>,
    focus: Option<Action>,
}
impl Control {
    fn active(&self, action: Action) -> bool {
        self.hover == Some(action) || self.focus == Some(action)
    }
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

fn option(
    surface: &mut Canvas,
    area: Area,
    label: &str,
    enabled: bool,
    action: Action,
    control: &Control,
) {
    let colors = surface.palette;
    if control.active(action) {
        surface.rounded(
            area,
            8.,
            colors.field,
            (control.focus == Some(action)).then_some(colors.accent),
        );
    }
    let Area(x, y, w, h) = area;
    let box_area = Area(x + 2, y + 9, 17, 17);
    surface.rounded(
        box_area,
        3.,
        if enabled { colors.accent } else { colors.paper },
        Some(if enabled { colors.accent } else { colors.muted }),
    );
    if enabled {
        let x = x as f32;
        let y = y as f32;
        surface.line(
            &[(x + 6., y + 17.), (x + 9.5, y + 20.), (x + 15., y + 13.5)],
            colors.white,
            1.5,
        );
    }
    text(
        surface,
        Area(x + 26, y, w - 26, h),
        label,
        14.,
        Weight::Medium,
        colors.ink,
    );
}

fn button(
    surface: &mut Canvas,
    area: Area,
    label: &str,
    primary: bool,
    action: Action,
    control: &Control,
) {
    let colors = surface.palette;
    let (fill, edge, ink) = if primary {
        (
            if control.active(action) {
                colors.accent_hover
            } else {
                colors.accent
            },
            colors.accent,
            colors.white,
        )
    } else {
        (if control.active(action) { colors.wash } else { colors.paper }, colors.rule, colors.ink)
    };
    if control.focus == Some(action) {
        let Area(x, y, w, h) = area;
        surface.rounded(Area(x - 3, y - 3, w + 6, h + 6), 10., colors.paper, Some(colors.accent));
    }
    surface.rounded(area, 6., fill, Some(edge));
    surface.text(area, label, 14., Weight::Demi, ink, Align::Center);
}

#[cfg(not(windows))]
pub fn preview(path: &std::path::Path, page: &str) -> Result<(), Box<dyn std::error::Error>> {
    let screen = match page {
        "done" => Page::Done {
            note: None,
            existed: false,
            updated: false,
        },
        "update" => Page::Options {
            folder: r"C:\Users\consultant\AppData\Local\Programs\Srez",
            updating: true,
            desktop: false,
            startup: false,
            take_snipping_shortcut: false,
        },
        "installing" => Page::Installing {
            seconds: 0.27,
            updating: false,
        },
        "failed" => Page::Failed {
            message: "Срез сейчас работает. Закрой его через меню в трее и повтори установку.",
            log: true,
        },
        _ => Page::Options {
            folder: r"C:\Users\consultant\AppData\Local\Programs\Srez",
            updating: false,
            desktop: false,
            startup: false,
            take_snipping_shortcut: false,
        },
    };
    let scale = std::env::var("SREZ_PREVIEW_SCALE")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|value| matches!(value, 100 | 125 | 150 | 200))
        .unwrap_or(150);
    let w = WIDTH as u32 * scale / 100;
    let h = HEIGHT as u32 * scale / 100;
    let mut image = render(&screen, w, h, None, None).ok_or("could not render setup")?;
    let corner = 8.0 * scale as f32 / 100.0;
    let stride = w as usize;
    for y in 0..corner.ceil() as usize {
        for x in 0..corner.ceil() as usize {
            let outer =
                ((corner - x as f32 - 0.5).hypot(corner - y as f32 - 0.5) - corner).clamp(0.0, 1.0);
            let alpha = ((1.0 - outer) * 255.0).round() as u16;
            let data = image.data_mut();
            for (px, py) in [
                (x, y),
                (w as usize - 1 - x, y),
                (x, h as usize - 1 - y),
                (w as usize - 1 - x, h as usize - 1 - y),
            ] {
                let base = (py * stride + px) * 4;
                for channel in &mut data[base..base + 3] {
                    *channel = (u16::from(*channel) * alpha / 255) as u8;
                }
                data[base + 3] = alpha as u8;
            }
        }
    }
    image.save_png(path)?;
    Ok(())
}
