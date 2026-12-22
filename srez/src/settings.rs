#[path = "settings_look.rs"]
mod look;
#[cfg(windows)]
pub(crate) use look::refresh as refresh_look;
use crate::config::{Config, Hotkey, Mode};
use srez_ui::{Align, Area, Canvas, Weight};
use std::sync::OnceLock;
use tiny_skia::Pixmap;

pub const WIDTH: i32 = 608;
pub const HEIGHT: i32 = 440;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    Capture,
    Video,
    Windows,
}

const SECTIONS: &[(Section, &str, Area)] = &[
    (Section::Capture, "Захват", Area(20, 54, 100, 32)),
    (Section::Video, "Запись", Area(124, 54, 100, 32)),
    (Section::Windows, "Windows", Area(228, 54, 112, 32)),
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

const CLOSE: Area = Area(568, 6, 32, 32);
const UPDATE: Area = Area(392, 395, 196, 32);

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
    fn controls(self, policy_owned: bool) -> &'static [Setting] {
        match self {
            Self::Capture => CAPTURE,
            Self::Video => VIDEO,
            Self::Windows if policy_owned => WINDOWS,
            Self::Windows => &WINDOWS[..2],
        }
    }
}

fn row(index: usize) -> Area {
    Area(22, 107 + index as i32 * 54, 564, 54)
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

const HISTORY: Area = Area(420, 6, 140, 32);
/// Srez has no icon in the notification area; this is where it is closed for good.
const EXIT: Area = Area(14, 395, 127, 32);

pub fn hit(section: Section, clip: bool, policy_owned: bool, x: i32, y: i32) -> Option<Control> {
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
            .controls(policy_owned)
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

/// The same controls hit by the pointer, in traversal order. Optional actions
/// do not leave a dead tab stop, and rows belong only to the selected page.
#[cfg(any(windows, test))]
fn focus_targets(section: Section, clip: bool, policy_owned: bool) -> impl Iterator<Item = (Control, Area)> {
    let rows = section.controls(policy_owned).iter().enumerate().flat_map(|(index, setting)| {
        let area = row(index);
        let holders: [Option<(Control, Area)>; 4] = match *setting {
            Setting::Control(control) => [Some((control, area)), None, None, None],
            Setting::Mode => std::array::from_fn(|i| MODES.get(i).map(|&m| (Control::ChooseMode(m), mode_choice(area, i)))),
            Setting::Fps => std::array::from_fn(|i| RATES.get(i).map(|&f| (Control::ChooseFps(f), fps_choice(area, i)))),
        };
        holders.into_iter().flatten()
    });
    SECTIONS.iter()
        .map(|&(tab, _, area)| (Control::Tab(tab), area))
        .chain(rows)
        .chain([(Control::Exit, EXIT), (Control::Update, UPDATE)])
        .chain(clip.then_some((Control::History, HISTORY)))
        .chain([(Control::Close, CLOSE)])
}

#[cfg(any(windows, test))]
pub fn next_focus(
    section: Section,
    clip: bool,
    policy_owned: bool,
    current: Option<Control>,
    reverse: bool,
) -> Option<Control> {
    let targets: Vec<_> = focus_targets(section, clip, policy_owned).collect();
    let len = targets.len();
    let index = current.and_then(|c| targets.iter().position(|&(v, _)| v == c));
    targets.get(match (index, reverse) {
        (Some(i), false) => (i + 1) % len,
        (Some(i), true) => (i + len - 1) % len,
        (None, false) => 0,
        (None, true) => len - 1,
    }).map(|&(c, _)| c)
}

#[cfg(any(windows, test))]
pub fn focus_area(section: Section, clip: bool, policy_owned: bool, control: Control) -> Option<Area> {
    focus_targets(section, clip, policy_owned)
        .find_map(|(c, area)| (c == control).then_some(area))
}

pub struct View<'a> {
    pub section: Section,
    pub clip: bool,
    pub config: &'a Config,
    pub capture: Option<Hotkey>,
    pub pin: Option<Hotkey>,
    pub listen: Option<bool>,
    pub hook_ok: bool,
    pub integration_enabled: bool,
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
                } else if !view.integration_enabled {
                    "Связь выключена. Сочетание у Windows"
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
                Some("Срез раньше запрещал запуск штатных «Ножниц»"),
                button("Снять старый запрет"),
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

/// The focusable unit for setting rows is the entire clickable row, not just
/// its switch glyph. Keyboard focus is painted last and never changes layout.
pub fn render_focused(view: &View<'_>, w: u32, h: u32, focus: Option<Area>) -> Option<Pixmap> {
    let look = look::current();
    let colors = look.canvas;
    let mut surface = Canvas::with_background(w, h, WIDTH, HEIGHT, colors.paper)?;
    surface.palette = colors;
    let hovered = |control| view.hover == Some(control);
    static LIGHT: OnceLock<Pixmap> = OnceLock::new();
    static DARK: OnceLock<Pixmap> = OnceLock::new();
    let art = if colors.paper == srez_ui::DARK.paper {
        DARK.get_or_init(|| Canvas::brand_mark(include_bytes!("../assets/settings-cover-dark.png")))
    } else {
        LIGHT.get_or_init(|| Canvas::brand_mark(include_bytes!("../assets/settings-cover.png")))
    };
    surface.rounded(Area(0, 0, WIDTH, 98), 0., colors.field, None);
    surface.picture(Area(20, 12, 20, 20), art);
    text(&mut surface, Area(49, 0, 330, 44), "Настройки Среза", 15., Weight::Demi, colors.ink);
    let glyph = |surface: &mut Canvas, name: &str, x, y| {
        if let Some(icon) = crate::glyphs::icon(name, (16 * w / WIDTH as u32).max(1), colors.ink) {
            surface.picture(Area(x, y, 16, 16), &icon);
        }
    };
    if hovered(Control::Close) { surface.rounded(CLOSE, 6., colors.tint, None); }
    glyph(&mut surface, "dismiss", CLOSE.0 + 8, CLOSE.1 + 8);
    if view.clip {
        if hovered(Control::History) { surface.rounded(HISTORY, 6., colors.tint, None); }
        glyph(&mut surface, "clipboard_paste", HISTORY.0 + 9, 14);
        text(&mut surface, Area(HISTORY.0 + 34, 6, 104, 32), "История Clip", 13., Weight::Regular, colors.ink);
    }
    for &(tab, title, area) in SECTIONS {
        let active = tab == view.section;
        if active || hovered(Control::Tab(tab)) {
            surface.rounded(area, 6., if active { colors.paper } else { colors.tint },
                active.then_some(colors.rule));
        }
        let name = match tab {
            Section::Capture => "camera",
            Section::Video => "video",
            Section::Windows => "desktop",
        };
        glyph(&mut surface, name, area.0 + 12, area.1 + 8);
        text(&mut surface, Area(area.0 + 36, area.1, area.2 - 38, area.3), title,
            13., if active { Weight::Demi } else { Weight::Regular }, colors.ink);
    }
    surface.line(&[(0., 98.), (WIDTH as f32, 98.)], colors.rule, 1.);
    for (index, &setting) in view.section.controls(view.snipping_blocked).iter().enumerate() {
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
            Value::Switch(active) => draw_switch(&mut surface, area, active, over),
        }
    }

    surface.rounded(Area(0, 382, WIDTH, 58), 0., colors.field, None);
    surface.line(&[(0., 382.), (WIDTH as f32, 382.)], colors.rule, 1.);
    if hovered(Control::Exit) { surface.rounded(EXIT, 6., colors.tint, None); }
    surface.text(EXIT, "Выйти из Среза", 13., Weight::Regular, colors.ink, Align::Center);
    if view.status.is_empty() {
        text(&mut surface, Area(158, 382, 216, 58), &format!("Версия {}", view.version),
            12., Weight::Regular, colors.muted);
    } else {
        surface.paragraph(Area(148, 387, 237, 48), view.status, 12., colors.muted);
    }
    button(
        &mut surface,
        UPDATE,
        view.update,
        hovered(Control::Update),
        false,
    );
    if let Some(Area(x, y, w, h)) = focus {
        let theme = look.theme;
        let stroke = i32::from(theme.metrics.focus_width);
        // One DIP clear of the border. The stroke lies on either side of its path.
        let inset = 1 + (stroke + 1) / 2;
        if stroke > 0 && w > inset * 2 && h > inset * 2 {
            let radius = (i32::from(theme.metrics.control_radius) - inset).max(0);
            surface.outline(Area(x + inset, y + inset, w - inset * 2, h - inset * 2),
                radius as f32, stroke as f32, theme.colors.focus.components());
        }
    }
    Some(surface.finish())
}

/// Rasterize the same Design switch model used by the SDK GPUI control,
/// without loading GPUI or changing the Settings hit area or Windows focus.
fn draw_switch(surface: &mut Canvas, row: Area, active: bool, hover: bool) {
    use native_ui::{Control as SdkControl, Interaction, Rgb};
    let paper = surface.palette.paper;
    let look = look::current();
    let theme = look.theme;
    let paint = theme.paint(
        SdkControl::Switch,
        Interaction { selected: active, hovered: hover, ..Interaction::default() },
    );
    let metrics = theme.metrics;
    let Area(x, y, width, height) = row;
    let track_w = i32::from(metrics.switch_width);
    let track_h = i32::from(metrics.switch_height);
    let thumb = i32::from(metrics.switch_thumb);
    let inset = i32::from(metrics.switch_inset);
    let right = x + width - 4;
    let left = right - track_w;
    let top = y + (height - track_h) / 2;
    let center = y + (height - thumb) / 2;
    let background = Rgb(paper.0, paper.1, paper.2);
    surface.rounded(
        Area(left, top, track_w, track_h),
        track_h as f32 / 2.,
        paint.fill.over(background).components(),
        paint.border.map(Rgb::components),
    );
    let thumb_x = if active { right - inset - thumb } else { left + inset };
    let color = if active { look.selection_text } else { theme.colors.muted };
    surface.rounded(Area(thumb_x, center, thumb, thumb), thumb as f32 / 2., color.components(), None);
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
        if active { look::current().selection_text.components() } else { colors.ink },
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
        integration_enabled: true,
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
    let pixmap = render_focused(
        &view,
        WIDTH as u32 * scale / 100,
        HEIGHT as u32 * scale / 100,
        None,
    )
    .ok_or("could not render settings")?;
    pixmap.save_png(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_and_control_hit_targets() {
        for &(tab, _, Area(x, y, w, h)) in SECTIONS {
            assert!(hit(tab, false, true, x + w / 2, y + h / 2) == Some(Control::Tab(tab)));
            assert!(tab.next(false).next(true) == tab);
            assert!(hit(tab, true, true, 470, 21) == Some(Control::History));
            assert!(hit(tab, false, true, 25, 410) == Some(Control::Exit));
            assert!(hit(tab, false, true, 470, 21).is_none());
            for (i, &item) in tab.controls(true).iter().enumerate() {
                let a = row(i);
                match item {
                    Setting::Mode => {
                        for (k, &m) in MODES.iter().enumerate() {
                            assert!(
                                hit(tab, false, true, mode_choice(a, k).0 + 4, a.1 + 20)
                                    == Some(Control::ChooseMode(m))
                            );
                        }
                    }
                    Setting::Fps => {
                        for (k, &fps) in RATES.iter().enumerate() {
                            assert!(
                                hit(tab, false, true, fps_choice(a, k).0 + 4, a.1 + 20)
                                    == Some(Control::ChooseFps(fps))
                            );
                        }
                    }
                    Setting::Control(c) => {
                        assert!(hit(tab, false, true, a.0 + a.2 - 15, a.1 + 25) == Some(c))
                    }
                }
            }
        }
    }

    #[test]
    fn keyboard_covers_only_visible_controls_and_wraps_in_both_directions() {
        for &(page, _, _) in SECTIONS {
            for clip in [false, true] {
                let targets: Vec<_> = focus_targets(page, clip, true).collect();
                assert!(next_focus(page, clip, true, None, false) == Some(Control::Tab(Section::Capture)));
                assert!(next_focus(page, clip, true, None, true) == Some(Control::Close));
                for (i, &(control, Area(x, y, w, h))) in targets.iter().enumerate() {
                    let c = Some(control);
                    assert!(hit(page, clip, true, x + w / 2, y + h / 2) == c);
                    assert!(next_focus(page, clip, true, c, false) == Some(targets[(i + 1) % targets.len()].0));
                    assert!(next_focus(page, clip, true, c, true) == Some(targets[(i + targets.len() - 1) % targets.len()].0));
                    assert!(focus_area(page, clip, true, control).is_some());
                }
                assert!(focus_area(page, clip, true, Control::History).is_some() == clip);
                assert!(focus_area(page, clip, true, Control::ChooseFps(60)).is_some() == (page == Section::Video));
            }
        }
    }

    #[test]
    fn old_policy_removal_is_not_exposed_without_owned_policy() {
        let a = row(2);
        assert!(hit(Section::Windows, false, false, a.0 + 4, a.1 + 20).is_none());
        assert!(focus_area(Section::Windows, false, false, Control::Snipping).is_none());
        assert!(focus_area(Section::Windows, false, true, Control::Snipping).is_some());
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
