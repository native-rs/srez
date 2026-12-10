#![cfg_attr(not(windows), allow(dead_code))]

use srez_ui::{
    ACCENT, ACCENT_HOVER, Align, Area, Canvas, FIELD, INK, MUTED, PAPER, RULE, WASH, WHITE, Weight,
};
use std::sync::OnceLock;
use tiny_skia::Pixmap;

pub const WIDTH: i32 = 552;
pub const HEIGHT: i32 = 570;

const CLOSE: Area = Area(504, 15, 32, 32);
const FIELD_AREA: Area = Area(32, 215, 488, 43);
const DESKTOP: Area = Area(32, 281, 488, 48);
const START: Area = Area(32, 329, 488, 48);
const NATIVE: Area = Area(32, 377, 488, 48);
const PRIMARY: Area = Area(362, 502, 158, 42);
const SECONDARY: Area = Area(32, 502, 178, 42);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Close,
    Folder,
    Desktop,
    Start,
    DisableSnipping,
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
        disable_snipping: bool,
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
                    ]);
                }
                out.extend([
                    control(NATIVE, Action::DisableSnipping),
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

fn cover() -> &'static Pixmap {
    static COVER: OnceLock<Pixmap> = OnceLock::new();
    COVER.get_or_init(|| {
        Pixmap::decode_png(include_bytes!("../assets/cover.png"))
            .expect("bundled cover is valid PNG")
    })
}

pub fn render(
    page: &Page<'_>,
    width: u32,
    height: u32,
    hover: Option<Action>,
    focus: Option<Action>,
) -> Option<Pixmap> {
    let mut surface = Canvas::new(width, height, WIDTH, HEIGHT)?;
    let control = Control { hover, focus };
    let installing = matches!(page, Page::Installing { .. });
    surface.line(&[(0., 62.), (552., 62.)], RULE, 1.);
    text(
        &mut surface,
        Area(32, 0, 159, 62),
        "native. / Срез",
        15.,
        Weight::Demi,
        INK,
    );
    if !installing {
        if control.active(Action::Close) {
            surface.rounded(
                CLOSE,
                7.,
                WASH,
                (focus == Some(Action::Close)).then_some(ACCENT),
            );
        }
        surface.line(&[(515., 26.), (525., 36.)], MUTED, 1.4);
        surface.line(&[(525., 26.), (515., 36.)], MUTED, 1.4);
    }

    let (heading, detail) = match page {
        Page::Options { updating: true, .. } => (
            "Обновить Срез",
            "Папка и ярлыки сохранятся. Перед обновлением закрой Срез в трее.",
        ),
        Page::Options { .. } => (
            "Установить Срез",
            "Выбери папку и настрой запуск в Windows.",
        ),
        Page::Installing { updating: true, .. } => {
            ("Обновляем Срез", "Windows заменяет файлы приложения.")
        }
        Page::Installing { .. } => ("Устанавливаем Срез", "Windows копирует файлы приложения."),
        Page::Done { existed: true, .. } => ("Срез уже установлен", ""),
        Page::Done { updated: true, .. } => ("Срез обновлён", ""),
        Page::Done { .. } => ("Срез установлен", ""),
        Page::Failed { .. } => ("Установка прервалась", ""),
    };
    text(
        &mut surface,
        Area(32, 93, 396, 51),
        heading,
        34.,
        Weight::Demi,
        INK,
    );
    surface.paragraph(Area(32, 144, 370, 49), detail, 14., MUTED);
    surface.picture(Area(423, 78, 105, 105), cover());
    surface.rounded(Area(0, 476, WIDTH, 94), 0., FIELD, None);
    surface.line(&[(0., 476.), (552., 476.)], RULE, 1.);

    match page {
        Page::Options {
            folder,
            updating,
            desktop,
            startup,
            disable_snipping,
        } => {
            text(
                &mut surface,
                Area(32, 185, 383, 26),
                "Папка установки",
                13.,
                Weight::Demi,
                INK,
            );
            let folder_active = control.active(Action::Folder);
            surface.rounded(
                FIELD_AREA,
                8.,
                if folder_active { FIELD } else { PAPER },
                Some(if folder_active { ACCENT } else { RULE }),
            );
            let limit = if *updating { 454. } else { 360. };
            let path = surface.shorten_path(folder, limit, 13.);
            text(
                &mut surface,
                Area(46, 215, limit as i32, 43),
                &path,
                13.,
                Weight::Regular,
                INK,
            );
            if !updating {
                surface.text(
                    Area(414, 215, 104, 43),
                    "Изменить",
                    13.,
                    Weight::Demi,
                    ACCENT,
                    Align::Center,
                );
                switch(
                    &mut surface,
                    DESKTOP,
                    "Создать ярлык на рабочем столе",
                    *desktop,
                    Action::Desktop,
                    &control,
                );
                switch(
                    &mut surface,
                    START,
                    "Запускать при входе в Windows",
                    *startup,
                    Action::Start,
                    &control,
                );
            }
            switch(
                &mut surface,
                NATIVE,
                "Отключить штатные «Ножницы»",
                *disable_snipping,
                Action::DisableSnipping,
                &control,
            );
            text(
                &mut surface,
                Area(32, 429, 485, 25),
                "Вернуть «Ножницы» можно в настройках Среза.",
                12.,
                Weight::Regular,
                MUTED,
            );
            text(
                &mut surface,
                SECONDARY,
                "Для текущего пользователя",
                12.,
                Weight::Regular,
                MUTED,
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
            surface.rounded(Area(32, 221, 488, 8), 4., WASH, None);
            let position = (183. * (1. - (seconds * 3.).cos())) as i32;
            surface.rounded(Area(32 + position, 221, 122, 8), 4., ACCENT, None);
        }
        Page::Done { note, .. } => {
            surface.rounded(Area(32, 191, 488, 108), 10., FIELD, Some(RULE));
            if let Some(note) = note {
                surface.paragraph(Area(48, 210, 449, 73), note, 14., MUTED);
            } else {
                text(
                    &mut surface,
                    Area(48, 203, 448, 32),
                    "Первая съёмка",
                    15.,
                    Weight::Demi,
                    INK,
                );
                surface.paragraph(
                    Area(48, 239, 441, 47),
                    "Открой Срез и нажми горячие клавиши, указанные в его настройках.",
                    14.,
                    MUTED,
                );
            }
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
            let error = srez_ui::DANGER;
            surface.rounded(Area(32, 191, 488, 178), 10., srez_ui::DANGER_WASH, None);
            surface.paragraph(Area(48, 211, 448, 138), message, 14., error);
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

fn switch(
    surface: &mut Canvas,
    area: Area,
    label: &str,
    enabled: bool,
    action: Action,
    control: &Control,
) {
    if control.active(action) {
        surface.rounded(
            area,
            8.,
            FIELD,
            (control.focus == Some(action)).then_some(ACCENT),
        );
    }
    let Area(x, y, w, h) = area;
    surface.line(
        &[(x as f32, (y + h) as f32), ((x + w) as f32, (y + h) as f32)],
        RULE,
        1.,
    );
    text(
        surface,
        Area(x + 2, y, w - 84, h),
        label,
        14.,
        Weight::Medium,
        INK,
    );
    let bg = if enabled { ACCENT } else { WASH };
    surface.rounded(
        Area(x + w - 48, y + 13, 44, 22),
        11.,
        bg,
        (!enabled).then_some(RULE),
    );
    surface.rounded(
        Area(x + w - if enabled { 24 } else { 44 }, y + 16, 16, 16),
        8.,
        WHITE,
        (!enabled).then_some(RULE),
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
    let (fill, edge, ink) = if primary {
        (
            if control.active(action) {
                ACCENT_HOVER
            } else {
                ACCENT
            },
            ACCENT,
            WHITE,
        )
    } else {
        (if control.active(action) { WASH } else { PAPER }, RULE, INK)
    };
    if control.focus == Some(action) {
        let Area(x, y, w, h) = area;
        surface.rounded(Area(x - 3, y - 3, w + 6, h + 6), 10., PAPER, Some(ACCENT));
    }
    surface.rounded(area, 8., fill, Some(edge));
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
            disable_snipping: false,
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
            disable_snipping: false,
        },
    };
    let w = WIDTH as u32 * 3 / 2;
    let h = HEIGHT as u32 * 3 / 2;
    let mut image = render(&screen, w, h, None, None).ok_or("could not render setup")?;
    let corner = 12.0_f32;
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
