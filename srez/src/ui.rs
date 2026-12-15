#![allow(unsafe_op_in_unsafe_fn)]
use crate::capture::{Color, Frame, Point, Rect};
use crate::native::*;
use srez_ui::{Area, Canvas};
use windows_sys::Win32::Graphics::Gdi::HDC;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Pen,
    Highlight,
    Line,
    Arrow,
    Box,
    Ellipse,
    Badge,
    Text,
    Blur,
    BlurBrush,
    Mask,
}
impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pen => "Перо",
            Self::Highlight => "Маркер",
            Self::Line => "Линия",
            Self::Arrow => "Стрелка",
            Self::Box => "Рамка",
            Self::Ellipse => "Эллипс",
            Self::Badge => "Нумерация шагов",
            Self::Text => "Текст",
            Self::Blur => "Размытие области",
            Self::BlurBrush => "Кисть блюра",
            Self::Mask => "Заливка",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Line => "Линия · Shift — 45°",
            Self::Arrow => "Стрелка · Shift — 45°",
            Self::Box => "Рамка · Shift — квадрат",
            Self::Ellipse => "Эллипс · Shift — круг",
            _ => self.name(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToolGroup {
    Brushes,
    Shapes,
    Redaction,
}

impl ToolGroup {
    pub fn tools(self) -> &'static [Tool] {
        match self {
            Self::Brushes => &[Tool::Pen, Tool::Highlight, Tool::BlurBrush],
            Self::Shapes => &[Tool::Box, Tool::Ellipse, Tool::Line, Tool::Arrow],
            Self::Redaction => &[Tool::Blur, Tool::Mask],
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Brushes => "Кисти",
            Self::Shapes => "Фигуры",
            Self::Redaction => "Скрыть данные",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditorMenu {
    Tools(ToolGroup),
    Appearance,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Crop, Eye, Screen, Record, Muted, Silent, Play, Folder,
    Shot,
    Video,
    Scroll,
    Pen,
    Highlight,
    Line,
    Arrow,
    Box,
    Ellipse,
    Badge,
    Text,
    Blur,
    BlurBrush,
    Mask,
    Pin,
    Copy,
    Save,
    Undo,
    Repeat,
    Close,
    Mic,
    Sound,
    Stop,
    Grip,
    MoveRegion,
    Plus,
    Palette,
    Minus,
    Fit,
    Confirm,
}
impl From<Tool> for Icon {
    fn from(tool: Tool) -> Self {
        match tool {
            Tool::Pen => Self::Pen,
            Tool::Highlight => Self::Highlight,
            Tool::Line => Self::Line,
            Tool::Arrow => Self::Arrow,
            Tool::Box => Self::Box,
            Tool::Ellipse => Self::Ellipse,
            Tool::Badge => Self::Badge,
            Tool::Text => Self::Text,
            Tool::Blur => Self::Blur,
            Tool::BlurBrush => Self::BlurBrush,
            Tool::Mask => Self::Mask,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    PreviewShot,
    AreaMenu,
    Close,
    Shot,
    RepeatShot,
    Edit,
    Video,
    Scroll,
    BeginScroll,
    ManualScroll,
    FinishScroll,
    CancelScroll,
    Tool(Tool),
    EditorMenu(EditorMenu),
    Color(usize),
    Undo,
    Pin,
    CopyShot,
    SaveShot,
    BlurStrength,
    StrokeWidth,
    CustomColor,
    MovePanel,
    MoveRegion,
    FullMonitor,
    ResetRegion,
    VideoFps(u32),
    Start,
    Stop,
    Mic,
    Sound,
    Folder,
    Hotkey(bool),
    DefaultMode(crate::config::Mode),
    Remember,
    Fps(u32),
    Cursor,
    Autorun,
    NativeSnipping,
    SnippingShortcut,
    Update,
    Mp4,
    Gif,
    Quality(usize),
    SaveExport,
    CopyExport,
    Play,
    Reveal,
    InputOk,
    InputCancel,
}

#[derive(Clone)]
pub struct Button {
    pub area: Rect,
    pub action: Action,
    pub caption: String,
    pub icon: Option<Icon>,
    pub style: Style,
}
#[derive(Clone, Copy)]
pub enum Style {
    Plain,
    Segment,
    Active,
    Primary,
    Quiet,
    Danger,
    Swatch(Color),
}
impl Button {
    pub fn new(
        area: Rect,
        action: Action,
        caption: impl Into<String>,
        icon: Option<Icon>,
        style: Style,
    ) -> Self {
        Self {
            area,
            action,
            caption: caption.into(),
            icon,
            style,
        }
    }
    pub fn paint(&self, dc: HDC, hover: Point, scale: f32) {
        let colors = srez_ui::current_palette();
        let s = |x: i32| (x as f32 * scale).round() as i32;
        let over = self.area.contains(hover);
        let style = self.style;
        let (bg, edge, fg) = match style {
            Style::Plain | Style::Segment if over => (colors.wash, colors.wash, colors.accent),
            Style::Plain | Style::Segment => (colors.paper, colors.paper, colors.ink),
            Style::Active => (colors.tint, colors.tint, colors.accent),
            Style::Primary => (if over { colors.accent_hover } else { colors.accent }, colors.accent, colors.white),
            Style::Quiet => (if over { colors.wash } else { colors.paper }, colors.rule, colors.ink),
            Style::Danger => (colors.danger_wash, if over { colors.danger } else { colors.danger_wash }, colors.danger),
            Style::Swatch(c) => (c, if over { colors.ink } else { colors.rule }, colors.ink),
        };
        let r = self.area;
        if matches!(style, Style::Swatch(_)) {
            round(dc, r.inset(s(4)), s(8), bg, edge);
            return;
        }
        let w = (r.w as f32 / scale).round() as i32;
        let h = (r.h as f32 / scale).round() as i32;
        let Some(mut surface) = Canvas::with_background(
            r.w as u32, r.h as u32, w, h, colors.paper,
        ) else { return };
        surface.rounded(Area(0, 0, w, h), 6., bg, (edge != bg).then_some(edge));
        let text = if let Some(icon) = self.icon {
            let pad = if self.caption.is_empty() {
                (w - 16) / 2
            } else if matches!(self.action, Action::CopyShot) && w == 146 {
                18
            } else if matches!(style, Style::Primary) {
                14
            } else {
                10
            };
            if let Some(glyph) = crate::glyphs::icon(icon.name(), s(16).max(1) as u32, fg) {
                surface.picture(Area(pad, (h - 16) / 2, 16, 16), &glyph);
            }
            Area(pad + 23, 0, w - pad - 24, h)
        } else {
            Area(0, 0, w, h)
        };
        if !self.caption.is_empty() {
            let align = if self.icon.is_some() { srez_ui::Align::Left } else { srez_ui::Align::Center };
            surface.text(text, &self.caption, 13., srez_ui::Weight::Regular, fg, align);
        }
        blit(dc, &frame_from_rgba(surface.finish()), r);
    }
}
pub fn hit(buttons: &[Button], p: Point) -> Option<Action> {
    buttons
        .iter()
        .find(|b| b.area.contains(p))
        .map(|b| b.action)
}
pub fn frame_from_rgba(image: tiny_skia::Pixmap) -> Frame {
    let (w, h) = (image.width() as i32, image.height() as i32);
    let mut data = image.take();
    for pixel in data.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Frame { w, h, data }
}

impl Icon {
    fn name(self) -> &'static str {
        match self {
            Self::Shot => "camera",
            Self::Video => "video",
            Self::Crop => "crop",
            Self::Screen => "desktop",
            Self::Record => "record",
            Self::MoveRegion => "hand_point",
            Self::Pen => "edit",
            Self::Arrow => "arrow_up_right",
            Self::Box | Self::Stop => "square",
            Self::Mask | Self::Blur | Self::BlurBrush => "eye_off",
            Self::Undo => "arrow_counterclockwise",
            Self::Eye => "eye",
            Self::Copy => "copy",
            Self::Save => "save",
            Self::Close => "dismiss",
            Self::Mic => "mic",
            Self::Sound => "speaker_2",
            Self::Muted => "mic_off",
            Self::Silent => "speaker_mute",
            Self::Play => "play",
            Self::Folder => "folder_open",
            Self::Text => "text_t",
            Self::Scroll => "arrow_down",
            Self::Repeat => "arrow_counterclockwise",
            Self::Pin => "pin",
            Self::Fit => "arrow_expand",
            Self::Plus => "zoom_in",
            Self::Minus => "zoom_out",
            Self::Confirm => "checkmark",
            Self::Highlight | Self::Line => "edit",
            Self::Badge | Self::Ellipse => "record",
            Self::Grip => "more_horizontal",
            Self::Palette => "settings",
        }
    }
}

pub fn draw_icon(dc: HDC, icon: Icon, r: Rect, ink: Color, background: Color) {
    let Some(mut surface) = Canvas::with_background(
        r.w.max(1) as u32, r.h.max(1) as u32, 16, 16, background,
    ) else { return };
    if let Some(glyph) = crate::glyphs::icon(icon.name(), r.w.max(1) as u32, ink) {
        surface.picture(Area(0, 0, 16, 16), &glyph);
    }
    blit(dc, &frame_from_rgba(surface.finish()), r);
}

// Composite on the existing dimmed desktop. Only the screen DC receives
// the shadow, never the captured pixels used for export or copying.
pub fn floating(dc: HDC, area: Rect, sf: f32, face: Color) {
    use windows_sys::Win32::Graphics::Gdi::{BitBlt, SRCCOPY};
    let margin = scale(sf, 17).max(1);
    let tile = area.inset(-margin);
    let fallback = || round(dc, area, scale(sf, 8), face, face);
    let Some(dib) = Dib::new(tile.w, tile.h) else { return fallback() };
    if unsafe { BitBlt(dib.dc, 0, 0, tile.w, tile.h, dc, tile.x, tile.y, SRCCOPY) } == 0 {
        return fallback();
    }
    let mut image = dib.frame();
    let radius = 8. * sf;
    let (hw, hh) = (area.w as f32 * 0.5, area.h as f32 * 0.5);
    for (i, px) in image.data.chunks_exact_mut(4).enumerate() {
        let x = (i % tile.w as usize) as f32 - margin as f32 + 0.5 - hw;
        let y = (i / tile.w as usize) as f32 - margin as f32 + 0.5 - hh;
        let dx = (x.abs() - hw + radius).max(0.);
        let dy = (y.abs() - hh + radius).max(0.);
        let distance = (dx * dx + dy * dy).sqrt() - radius;
        let cover = (0.5 - distance).clamp(0., 1.);
        let shade = (1. - (distance - y.signum() * 3. * sf) / (14. * sf)).clamp(0., 1.);
        let alpha = (1. - cover) * (1. - 0.22 * shade * shade);
        for (c, f) in px[..3].iter_mut().zip([face.2, face.1, face.0]) {
            *c = (*c as f32 * alpha + f as f32 * cover).round() as u8;
        }
    }
    blit(dc, &image, tile);
}

pub fn scale(sf: f32, value: i32) -> i32 {
    (sf * value as f32).round() as i32
}

pub fn slider(dc: HDC, r: Rect, value: f64, scale: f32) {
    let colors = srez_ui::current_palette();
    let y = r.y + r.h / 2;
    let h = self::scale(scale, 5).max(3);
    let x = r.x + (r.w as f64 * value.clamp(0.0, 1.0)).round() as i32;
    round(
        dc,
        Rect::new(r.x, y - h / 2, r.w, h),
        h / 2,
        colors.rule,
        colors.rule,
    );
    if x > r.x {
        round(
            dc,
            Rect::new(r.x, y - h / 2, x - r.x, h),
            h / 2,
            colors.accent,
            colors.accent,
        );
    }
    let dot = (scale * 14.).round() as i32;
    round(
        dc,
        Rect::new(x - dot / 2, y - dot / 2, dot, dot),
        dot / 2,
        colors.white,
        colors.accent,
    );
}
