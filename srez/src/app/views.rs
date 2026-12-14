#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use crate::ui::{Button, Icon, Style, ToolGroup};
use windows_sys::Win32::Graphics::Gdi::HDC;

const CAPTURE_WIDTH: i32 = 544;
const CAPTURE_HEIGHT: i32 = 52;
const EDIT_WIDTH: i32 = 614;
const EDIT_HEIGHT: i32 = 52;
const VIDEO_HEIGHT: i32 = 148;
const SCROLL_HEIGHT: i32 = 103;

pub(super) const PREVIEW_WIDTH: i32 = 718;
pub(super) const PREVIEW_HEIGHT: i32 = 598;
pub(super) const RECORDER_WIDTH: i32 = 246;
pub(super) const RECORDER_HEIGHT: i32 = 50;

impl App {
    fn show_repeat_control(&self, sel: &Selection) -> bool {
        self.last_region.is_some() && !sel.editing() && matches!(sel.mode, Mode::Shot | Mode::Edit)
    }

    pub(super) fn overlay_position(&self, sel: &Selection) -> (Rect, Rect, f32) {
        let width = if sel.editing() {
            EDIT_WIDTH
        } else {
            CAPTURE_WIDTH
        };
        let height = if sel.editing() {
            EDIT_HEIGHT
        } else {
            match sel.mode {
                Mode::Video => VIDEO_HEIGHT,
                Mode::Scroll => SCROLL_HEIGHT,
                _ => CAPTURE_HEIGHT,
            }
        };
        let editor_screen = || {
            let global = sel.target.offset(sel.desk.x, sel.desk.y);
            let (_, screen, _) =
                monitor(Point::new(global.x + global.w / 2, global.y + global.h / 2));
            screen.offset(-sel.desk.x, -sel.desk.y)
        };
        let screen = sel.toolbar_position.map_or_else(
            || {
                if sel.editing() {
                    editor_screen()
                } else {
                    sel.panel_monitor
                }
            },
            |(_, screen)| screen,
        );
        let placement_height = if sel.editing() {
            height + 2 * (174 + 7)
        } else {
            height
        };
        let sf = sel
            .scale
            .min((screen.w - 16).max(1) as f32 / width as f32)
            .min((screen.h - 16).max(1) as f32 / placement_height as f32);
        let s = |x| ui::scale(sf, x);
        let position = capture::placed_toolbar(
            sel.editing().then_some(sel.target),
            screen,
            (s(width), s(height)),
            s(13),
            sel.toolbar_position.map(|(position, _)| position),
        );
        (position, screen, sf)
    }

    pub(super) fn overlay_layout(&self, sel: &Selection) -> (Rect, Vec<Button>) {
        let (panel, bounds, sf) = self.overlay_position(sel);
        let s = |x| ui::scale(sf, x);
        let item = |x, y, w, h| Rect::new(panel.x + s(x), panel.y + s(y), s(w), s(h));
        let mut buttons = Vec::new();
        let mut add = |rect, action, title, icon, style| {
            buttons.push(Button::new(rect, action, title, icon, style));
        };
        let active = |selected| {
            if selected {
                Style::Active
            } else {
                Style::Segment
            }
        };
        add(
            item(6, 8, 24, 36),
            Action::MovePanel,
            "",
            Some(Icon::Grip),
            Style::Plain,
        );
        if sel.editing() {
            if sel.pin_target.is_none() {
                add(
                    item(37, 8, 33, 36),
                    Action::MoveRegion,
                    "",
                    Some(Icon::MoveRegion),
                    active(sel.move_region),
                );
            }
            for (x, group) in [
                (81, ToolGroup::Brushes),
                (130, ToolGroup::Shapes),
                (179, ToolGroup::Redaction),
            ] {
                let menu = EditorMenu::Tools(group);
                let current = group.tools().contains(&sel.tool);
                let icon = if current { sel.tool } else { group.tools()[0] };
                let selected = sel.editor_menu == Some(menu) || (!sel.move_region && current);
                add(
                    item(x, 8, 44, 36),
                    Action::EditorMenu(menu),
                    "",
                    Some(icon.into()),
                    active(selected),
                );
            }
            for (x, tool) in [(227, Tool::Text), (263, Tool::Badge)] {
                add(
                    item(x, 8, 34, 36),
                    Action::Tool(tool),
                    "",
                    Some(tool.into()),
                    active(!sel.move_region && sel.tool == tool),
                );
            }
            let appearance = EditorMenu::Appearance;
            add(
                item(307, 8, 38, 36),
                Action::EditorMenu(appearance),
                "",
                Some(Icon::Palette),
                active(sel.editor_menu == Some(appearance)),
            );
            let pinned = sel.pin_target.is_some();
            for (x, action, icon) in [
                (360, Action::Undo, Icon::Undo),
                (397, Action::SaveShot, Icon::Save),
                (
                    434,
                    if pinned {
                        Action::CopyShot
                    } else {
                        Action::Pin
                    },
                    if pinned { Icon::Copy } else { Icon::Pin },
                ),
            ] {
                add(item(x, 8, 33, 36), action, "", Some(icon), Style::Plain);
            }
            add(
                item(474, 8, 100, 36),
                if pinned {
                    Action::Pin
                } else {
                    Action::CopyShot
                },
                if pinned {
                    "Готово"
                } else {
                    "В буфер"
                },
                Some(if pinned { Icon::Confirm } else { Icon::Copy }),
                Style::Primary,
            );
            add(
                item(579, 8, 29, 36),
                Action::Close,
                "",
                Some(Icon::Close),
                Style::Plain,
            );
            if let Some((popover, menu)) = Self::editor_popover(sel, panel, bounds, sf) {
                Self::editor_menu_buttons(&mut buttons, sel, popover, menu, sf);
            }
        } else {
            for (x, w, mode, action, title, icon) in [
                (39, 93, Mode::Shot, Action::Shot, "Снимок", Icon::Shot),
                (136, 108, Mode::Edit, Action::Edit, "Разметка", Icon::Pen),
                (248, 83, Mode::Video, Action::Video, "Видео", Icon::Video),
                (
                    335,
                    130,
                    Mode::Scroll,
                    Action::Scroll,
                    "Прокрутка",
                    Icon::Scroll,
                ),
            ] {
                add(
                    item(x, 8, w, 36),
                    action,
                    title,
                    Some(icon),
                    active(sel.mode == mode),
                );
            }
            if self.show_repeat_control(sel) {
                add(
                    item(467, 8, 33, 36),
                    Action::RepeatShot,
                    "",
                    Some(Icon::Repeat),
                    Style::Plain,
                );
            }
            add(
                item(507, 8, 30, 36),
                Action::Close,
                "",
                Some(Icon::Close),
                Style::Plain,
            );
            if sel.mode == Mode::Video {
                for (x, w, action, title, icon, selected) in [
                    (12, 108, Action::Mic, "Микрофон", Some(Icon::Mic), sel.mic),
                    (
                        124,
                        132,
                        Action::Sound,
                        "Звук системы",
                        Some(Icon::Sound),
                        sel.sound,
                    ),
                    (261, 80, Action::Cursor, "Курсор", None, self.config.cursor),
                    (369, 79, Action::VideoFps(30), "30 FPS", None, sel.fps == 30),
                    (453, 79, Action::VideoFps(60), "60 FPS", None, sel.fps == 60),
                ] {
                    add(item(x, 57, w, 34), action, title, icon, active(selected));
                }
                add(
                    item(12, 101, 135, 35),
                    Action::FullMonitor,
                    "Весь монитор",
                    Some(Icon::Fit),
                    Style::Quiet,
                );
                if sel.target.w > 0 && sel.target.h > 0 {
                    add(
                        item(151, 101, 95, 35),
                        Action::ResetRegion,
                        "Сбросить",
                        None,
                        Style::Plain,
                    );
                }
                if sel.area_ready() {
                    add(
                        item(393, 101, 139, 35),
                        Action::Start,
                        "Записать",
                        Some(Icon::Video),
                        Style::Primary,
                    );
                }
            } else if sel.mode == Mode::Scroll && sel.area_ready() {
                add(
                    item(382, 58, 150, 33),
                    Action::BeginScroll,
                    "Снять страницу",
                    Some(Icon::Scroll),
                    Style::Primary,
                );
            }
        }
        (panel, buttons)
    }

    pub(super) fn editor_popover(
        sel: &Selection,
        panel: Rect,
        bounds: Rect,
        sf: f32,
    ) -> Option<(Rect, EditorMenu)> {
        let menu = sel.editor_menu?;
        let s = |x| ui::scale(sf, x);
        let (anchor, width, height) = match menu {
            EditorMenu::Tools(group) => {
                let x = match group {
                    ToolGroup::Brushes => 104,
                    ToolGroup::Shapes => 152,
                    ToolGroup::Redaction => 200,
                };
                (x, 192, 38 + 34 * group.tools().len() as i32)
            }
            EditorMenu::Appearance => {
                let rows = [Action::StrokeWidth, Action::BlurStrength]
                    .into_iter()
                    .filter(|&action| slider_row(sel.tool, action).is_some())
                    .count() as i32;
                (327, 266, 76 + 35 * rows)
            }
        };
        let w = s(width);
        let h = s(height);
        let above = panel.y - s(7) - h;
        let below = panel.bottom() + s(7);
        let prefer_above = panel.bottom() <= sel.target.y;
        let y = if above >= bounds.y && (prefer_above || below + h > bounds.bottom()) {
            above
        } else {
            below.min(bounds.bottom() - h).max(bounds.y)
        };
        let x = (panel.x + s(anchor) - w / 2).clamp(bounds.x, (bounds.right() - w).max(bounds.x));
        Some((Rect::new(x, y, w, h), menu))
    }

    fn editor_menu_buttons(
        buttons: &mut Vec<Button>,
        sel: &Selection,
        popover: Rect,
        menu: EditorMenu,
        sf: f32,
    ) {
        let s = |x| ui::scale(sf, x);
        let item = |x, y, w, h| Rect::new(popover.x + s(x), popover.y + s(y), s(w), s(h));
        match menu {
            EditorMenu::Tools(group) => {
                for (i, &tool) in group.tools().iter().enumerate() {
                    let style = if sel.tool == tool {
                        Style::Active
                    } else {
                        Style::Plain
                    };
                    buttons.push(Button::new(
                        item(7, 32 + i as i32 * 34, 178, 33),
                        Action::Tool(tool),
                        tool.name(),
                        Some(tool.into()),
                        style,
                    ));
                }
            }
            EditorMenu::Appearance => {
                for (i, color) in capture::COLORS.into_iter().enumerate() {
                    buttons.push(Button::new(
                        item(12 + i as i32 * 33, 33, 29, 29),
                        Action::Color(i),
                        "",
                        None,
                        Style::Swatch(color),
                    ));
                }
                buttons.push(Button::new(
                    item(186, 31, 65, 34),
                    Action::CustomColor,
                    "",
                    Some(Icon::Palette),
                    Style::Quiet,
                ));
                for action in [Action::StrokeWidth, Action::BlurStrength] {
                    if let Some(track) = Self::editor_slider(sel.tool, popover, sf, action) {
                        buttons.push(Button::new(track, action, "", None, Style::Plain));
                    }
                }
            }
        }
    }

    pub(super) fn editor_slider(
        tool: Tool,
        popover: Rect,
        sf: f32,
        action: Action,
    ) -> Option<Rect> {
        let s = |x| ui::scale(sf, x);
        let row = slider_row(tool, action)?;
        Some(Rect::new(
            popover.x + s(116),
            popover.y + s(72 + row * 35),
            s(91),
            s(27),
        ))
    }

    pub(super) fn settings_action(&self, p: Point, area: Rect) -> Option<crate::settings::Control> {
        crate::settings::hit(
            self.settings_section,
            self.clip_available,
            p.x * crate::settings::WIDTH / area.w.max(1),
            p.y * crate::settings::HEIGHT / area.h.max(1),
        )
    }

    pub(super) fn record_layout(&self) -> Vec<Button> {
        let s = |x| ui::scale(self.bar_scale, x);
        if let Some(scroll) = &self.scroll {
            let automatic = matches!(scroll.drive, ScrollDrive::Auto(_));
            let x = if automatic { 136 } else { 15 };
            let mut items = vec![
                (x, 125, Action::FinishScroll, "Скопировать", Style::Primary),
                (x + 130, 79, Action::CancelScroll, "Отмена", Style::Plain),
            ];
            if automatic {
                items.push((15, 113, Action::ManualScroll, "Вручную", Style::Quiet));
            }
            return items
                .into_iter()
                .map(|(x, w, action, text, style)| {
                    Button::new(
                        Rect::new(s(x), s(48), s(w), s(32)),
                        action,
                        text,
                        None,
                        style,
                    )
                })
                .collect();
        }
        let Some(record) = self.record.as_ref().filter(|record| !record.stopping) else {
            return Vec::new();
        };
        let text = if record.started.is_none() {
            "Отмена"
        } else {
            "Остановить"
        };
        let stop = Button::new(
            Rect::new(s(111), s(7), s(127), s(36)),
            Action::Stop,
            text,
            Some(Icon::Stop),
            Style::Danger,
        );
        vec![stop]
    }
    pub(super) fn preview_layout(&self) -> (Vec<Button>, Rect) {
        let s = |x| ui::scale(self.preview_scale, x);
        let item = |x, y, w, h| Rect::new(s(x), s(y), s(w), s(h));
        let Some(view) = self.preview.as_ref() else {
            return (Vec::new(), Rect::default());
        };
        let active = |selected| {
            if selected {
                Style::Active
            } else {
                Style::Plain
            }
        };
        let mut buttons = vec![
            Button::new(
                item(663, 13, 35, 33),
                Action::Close,
                "",
                Some(Icon::Close),
                Style::Plain,
            ),
            Button::new(
                item(112, 451, 61, 31),
                Action::Mp4,
                "MP4",
                None,
                active(view.format == Format::Mp4),
            ),
            Button::new(
                item(176, 451, 58, 31),
                Action::Gif,
                "GIF",
                None,
                active(view.format == Format::Gif),
            ),
            Button::new(
                item(21, 390, 157, 30),
                Action::Play,
                "Смотреть запись",
                None,
                Style::Quiet,
            ),
            Button::new(
                item(185, 390, 137, 30),
                Action::Reveal,
                "Показать в папке",
                None,
                Style::Plain,
            ),
            Button::new(
                item(555, 536, 142, 41),
                Action::CopyExport,
                "Копировать",
                Some(Icon::Copy),
                Style::Primary,
            ),
            Button::new(
                item(405, 536, 140, 41),
                Action::SaveExport,
                "Сохранить…",
                Some(Icon::Save),
                Style::Quiet,
            ),
        ];
        for (i, quality) in Quality::ALL.into_iter().enumerate() {
            buttons.push(Button::new(
                item(362 + i as i32 * 105, 451, 101, 31),
                Action::Quality(i),
                quality.label(),
                None,
                active(view.quality == quality),
            ));
        }
        (buttons, item(32, 340, 654, 29))
    }
    pub(super) fn input_layout(&self) -> Vec<Button> {
        let Some(input) = self.input.as_ref() else {
            return Vec::new();
        };
        let s = |x| ui::scale(input.scale, x);
        let is_palette = input.palette.is_some();
        let (cancel, apply, y) = if is_palette {
            (121, 233, 322)
        } else {
            (233, 345, 105)
        };
        let buttons = vec![
            Button::new(
                Rect::new(s(cancel), s(y), s(102), s(34)),
                Action::InputCancel,
                "Отмена",
                None,
                Style::Quiet,
            ),
            Button::new(
                Rect::new(s(apply), s(y), s(if is_palette { 99 } else { 107 }), s(34)),
                Action::InputOk,
                "Готово",
                None,
                Style::Primary,
            ),
        ];
        buttons
    }

    pub(super) fn draw(&self, hwnd: HWND) {
        let colors = srez_ui::current_palette();
        paint(hwnd, |dc, dirty| {
            if hwnd == self.overlay {
                if let Some(view) = self.selection.as_ref() {
                    self.paint_overlay(dc, view, dirty);
                }
            } else if hwnd == self.settings {
                self.paint_settings(dc, client(hwnd));
            } else if hwnd == self.recorder {
                self.paint_recorder(dc, client(hwnd));
            } else if hwnd == self.notice_win {
                let area = client(hwnd);
                let scale = monitor_scale(monitor(Point::new(
                    window_area(hwnd).x,
                    window_area(hwnd).y,
                )).0);
                let s = |x| ui::scale(scale, x);
                fill(dc, area, colors.paper);
                round(dc, area.inset(1), s(8), colors.paper, colors.rule);
                label(
                    dc,
                    Rect::new(s(16), 0, area.w - s(32), area.h),
                    &self.notice_text.borrow(),
                    s(13),
                    false,
                    colors.ink,
                    false,
                );
            } else if self.recording_shades.contains(&hwnd) {
                if let Some(record) = &self.record {
                    fill(dc, dirty, BACK);
                    let area = window_area(hwnd);
                    let edge = record.region.inset(-3).intersect(area);
                    if edge.w > 0 && edge.h > 0 {
                        fill(dc, edge.offset(-area.x, -area.y), colors.danger);
                    }
                }
            } else if hwnd == self.preview_win {
                self.paint_preview(dc, client(hwnd));
            } else if self.input.as_ref().is_some_and(|i| i.hwnd == hwnd) {
                let input = self.input.as_ref().unwrap();
                let s = |x| ui::scale(input.scale, x);
                if let Some(palette) = &input.palette {
                    self.paint_palette(dc, input, palette);
                    return;
                }
                fill(dc, client(hwnd), colors.paper);
                outline(dc, client(hwnd), colors.rule, 1);
                let caption = match input.kind {
                    InputKind::Folder => "Папка экспорта",
                    InputKind::Color => unreachable!(),
                    InputKind::Text(_) => "Текст на снимке",
                };
                label(
                    dc,
                    Rect::new(s(16), s(7), s(432), s(36)),
                    caption,
                    s(19),
                    true,
                    colors.ink,
                    false,
                );
                fill(dc, Rect::new(0, s(96), s(464), 1), colors.rule);
                for button in self.input_layout() {
                    button.paint(dc, self.hover, input.scale);
                }
            } else if let Some(pin) = self.pins.get(&(hwnd as isize)) {
                self.paint_pin(dc, client(hwnd), pin);
            }
        });
    }

    fn paint_palette(&self, dc: HDC, input: &Input, palette: &ColorInput) {
        let colors = srez_ui::current_palette();
        let s = |number| ui::scale(input.scale, number);
        let r = |x, y, w, h| Rect::new(s(x), s(y), s(w), s(h));
        fill(dc, client(input.hwnd), colors.paper);
        outline(dc, client(input.hwnd), colors.rule, 1);
        fill(dc, r(0, 47, palette::WIDTH, 1), colors.rule);
        label(
            dc,
            r(18, 5, 284, 40),
            "Цвет разметки",
            s(21),
            true,
            colors.ink,
            false,
        );
        round(dc, r(18, 279, 38, 32), s(6), palette.picker.color(), colors.rule);
        label(
            dc,
            r(66, 279, 122, 32),
            "Выбранный цвет",
            s(12),
            false,
            colors.muted,
            false,
        );
        fill(dc, r(0, 317, palette::WIDTH, 1), colors.rule);
        for (surface, frame) in [
            (Surface::Plane, &palette.plane),
            (Surface::Hue, &palette.hues),
        ] {
            let rect = input.palette_region(surface);
            blit(dc, frame, rect);
            outline(dc, rect.inset(-1), colors.rule, 1);
            let p = palette.picker.cursor(surface, rect);
            let cursor = if surface == Surface::Plane {
                Rect::new(p.x - s(6), p.y - s(6), s(12), s(12))
            } else {
                Rect::new(p.x - s(4), rect.y - s(3), s(8), rect.h + s(6))
            };
            round(dc, cursor, s(3), (255, 255, 255), colors.ink);
            fill(dc, cursor.inset(s(3)), palette.picker.color());
        }
        label(dc, r(187, 279, 33, 32), "HEX", s(12), true, colors.muted, false);
        if palette.invalid_hex {
            label(
                dc,
                r(18, 322, 106, 34),
                "Нужен #RRGGBB",
                s(11),
                false,
                colors.accent,
                false,
            );
        }
        for button in self.input_layout() {
            button.paint(dc, self.hover, input.scale);
        }
    }

    fn paint_overlay(&self, dc: HDC, sel: &Selection, dirty: Rect) {
        let colors = srez_ui::current_palette();
        let sf = sel.scale;
        let s = |x| ui::scale(sf, x);
        let area = sel.shot.bounds();
        let target = sel.target;
        blit(dc, &sel.dim, area);
        if target.w > 0 && target.h > 0 {
            unsafe {
                let saved = SaveDC(dc);
                IntersectClipRect(dc, target.x, target.y, target.right(), target.bottom());
                if let Some(frame) = sel.live_blur.as_ref() {
                    blit(dc, &frame.frame, target);
                } else if let Some(drag) = sel.region_drag {
                    blit(dc, &sel.shot, area);
                    if let Some(frame) = &sel.rendered {
                        blit(dc, frame, drag.region);
                    }
                } else if let Some(frame) = &sel.rendered {
                    blit(dc, frame, target);
                } else {
                    blit(dc, &sel.shot, area);
                }
                RestoreDC(dc, saved);
            }
        }
        if target.w > 1 && target.h > 1 {
            contrast_outline(dc, &sel.shot, target, s(2).max(2), s(8).max(4));
            if let Some(mark) = sel.drawing.as_ref() {
                draw_mark_preview(dc, mark, sel, dirty);
            }
            let shape = sel.editable_shape();
            if let Some(Mark::Blur(r, _)) = sel
                .blur_selection
                .filter(|&i| shape.is_none_or(|(index, _)| i != index))
                .and_then(|i| sel.edits.get(i))
            {
                outline(dc, sel.project_rect(*r).inset(-1), colors.accent, 1);
            }
            if sel.pin_target.is_none()
                && sel.anchor.is_none()
                && sel.drawing.is_none()
                && (sel.editing() || matches!(sel.mode, Mode::Video | Mode::Scroll))
            {
                let d = s(8).max(5);
                for x in [target.x, target.right()] {
                    for y in [target.y, target.bottom()] {
                        round(
                            dc,
                            Rect::new(x - d / 2, y - d / 2, d, d),
                            s(2),
                            srez_ui::WHITE,
                            BACK,
                        );
                    }
                }
            }
            if let Some((_, geometry)) = shape {
                let dark = srez_ui::GRAPHITE;
                let light = srez_ui::WHITE;
                let size = s(7).max(5);
                let handle = |p: Point| {
                    round(
                        dc,
                        Rect::new(p.x - size / 2, p.y - size / 2, size, size),
                        s(2),
                        light,
                        dark,
                    );
                };
                unsafe {
                    let saved = SaveDC(dc);
                    let visible = target.inset(-size);
                    IntersectClipRect(dc, visible.x, visible.y, visible.right(), visible.bottom());
                    match sel.project_geometry(geometry) {
                        MarkGeometry::Area(rect) => {
                            outline(dc, rect.inset(-2), dark, 1);
                            outline(dc, rect.inset(-1), light, 1);
                            for (p, _) in capture::corners(rect) {
                                handle(p);
                            }
                        }
                        MarkGeometry::Segment(a, b) => {
                            handle(a);
                            handle(b);
                        }
                        MarkGeometry::Badge(p, radius) => {
                            let rect =
                                Rect::new(p.x - radius, p.y - radius, radius * 2, radius * 2);
                            ellipse(dc, rect.inset(-2), dark, 1, None);
                            ellipse(dc, rect.inset(-1), light, 1, None);
                        }
                    }
                    RestoreDC(dc, saved);
                }
            }
            if !sel.editing() && sel.mode != Mode::Video && target.w >= s(40) {
                let w = s(120);
                let x = (target.right() - w).max(area.x);
                let below = target.bottom() + s(8);
                let y = if below + s(24) <= area.bottom() {
                    below
                } else {
                    target.y - s(32)
                };
                let tag = Rect::new(x, y, w, s(24));
                if area.intersect(tag) == tag {
                    round(dc, tag, s(6), colors.paper, colors.rule);
                    label(
                        dc,
                        tag,
                        &format!("{} × {} px", target.w, target.h),
                        s(12),
                        true,
                        colors.ink,
                        true,
                    );
                }
            }
        }
        if sel.drawing.is_some()
            || self
                .input
                .as_ref()
                .is_some_and(|input| matches!(input.kind, InputKind::Text(_)))
        {
            return;
        }
        let (panel, buttons) = self.overlay_layout(sel);
        let (_, bounds, sf) = self.overlay_position(sel);
        let s = |x| ui::scale(sf, x);
        let menu = Self::editor_popover(sel, panel, bounds, sf);
        round(dc, panel, s(8), colors.paper, colors.rule);
        let divider = |x| {
            fill(
                dc,
                Rect::new(panel.x + s(x), panel.y + s(12), 1, s(28)),
                colors.rule,
            )
        };
        divider(33);
        if sel.editing() {
            divider(76);
            divider(301);
            divider(351);
        } else if matches!(sel.mode, Mode::Video | Mode::Scroll) {
            fill(
                dc,
                Rect::new(panel.x + s(10), panel.y + s(50), panel.w - s(20), 1),
                colors.rule,
            );
        }
        if let Some((popover, kind)) = menu {
            round(dc, popover, s(8), colors.paper, colors.rule);
            let name = match kind {
                EditorMenu::Tools(group) => group.label(),
                EditorMenu::Appearance => "Цвет и толщина",
            };
            let heading = Rect::new(
                popover.x + s(14),
                popover.y + s(4),
                popover.w - s(28),
                s(24),
            );
            label(dc, heading, name, s(12), true, colors.muted, false);
        }
        for button in &buttons {
            if !matches!(button.action, Action::StrokeWidth | Action::BlurStrength) {
                button.paint(dc, sel.hover, sf);
            }
        }
        if sel.mode == Mode::Video && !sel.editing() {
            fill(
                dc,
                Rect::new(panel.x + s(12), panel.y + s(95), panel.w - s(24), 1),
                colors.rule,
            );
            if sel.area_ready() {
                label(
                    dc,
                    Rect::new(panel.x + s(266), panel.y + s(101), s(123), s(35)),
                    &format!("{} × {} px", target.w & !1, target.h & !1),
                    s(12),
                    false,
                    colors.muted,
                    false,
                );
            } else {
                let unavailable = Rect::new(panel.x + s(393), panel.y + s(101), s(139), s(35));
                round(dc, unavailable, s(10), colors.channel, colors.rule);
                label(dc, unavailable, "Выдели область", s(12), false, colors.muted, true);
            }
        }
        if sel.mode == Mode::Scroll && !sel.editing() {
            let help = if sel.area_ready() {
                "Прокрутка начинается с выделенной области"
            } else {
                "Выдели видимую часть страницы"
            };
            label(
                dc,
                Rect::new(panel.x + s(16), panel.y + s(58), s(365), s(34)),
                help,
                s(13),
                false,
                colors.muted,
                false,
            );
        }
        if sel.editing() {
            let tint = Rect::new(panel.x + s(318), panel.y + s(39), s(17), s(2));
            round(dc, tint, s(1), sel.color, sel.color);
            if let Some((popover, EditorMenu::Appearance)) = menu {
                Self::paint_appearance(dc, sel, popover, sf);
            }
        }
        if menu.is_some() {
            return;
        }
        let caption = ui::hit(&buttons, sel.hover).and_then(|action| match action {
            Action::Shot => Some("Выделить и скопировать"),
            Action::Edit => Some("Снимок с разметкой"),
            Action::Scroll => Some("Длинный снимок страницы"),
            Action::RepeatShot => Some("Снять ту же область · R"),
            Action::MovePanel => Some("Перетащить панель"),
            Action::MoveRegion => Some("Переместить область · Пробел"),
            Action::Start => Some("Начать запись · Enter"),
            Action::Tool(tool) => Some(tool.label()),
            Action::EditorMenu(EditorMenu::Tools(group)) => Some(group.label()),
            Action::EditorMenu(EditorMenu::Appearance) => Some("Цвет и толщина"),
            Action::Pin if sel.pin_target.is_some() => Some("Применить к снимку"),
            Action::Pin => Some("Закрепить поверх окон"),
            Action::Undo => Some("Отменить · Ctrl+Z"),
            Action::SaveShot => Some("Сохранить PNG · Ctrl+S"),
            Action::CopyShot => Some("Копировать · Ctrl+C"),
            Action::CustomColor => Some("Палитра цветов"),
            _ => None,
        });
        if let Some(caption) = caption {
            let below = panel.bottom() + s(7);
            let y = if below + s(28) <= bounds.bottom() {
                below
            } else {
                (panel.y - s(35)).max(bounds.y)
            };
            let bubble = Rect::new(panel.x + (panel.w - s(204)) / 2, y, s(204), s(28));
            round(dc, bubble, s(6), colors.paper, colors.rule);
            label(dc, bubble, caption, s(12), false, colors.ink, true);
        }
    }

    fn paint_appearance(dc: HDC, sel: &Selection, popover: Rect, sf: f32) {
        let colors = srez_ui::current_palette();
        let s = |x| ui::scale(sf, x);
        if let Some(index) = capture::COLORS.iter().position(|color| *color == sel.color) {
            outline(
                dc,
                Rect::new(
                    popover.x + s(14 + index as i32 * 33),
                    popover.y + s(35),
                    s(25),
                    s(25),
                ),
                colors.accent,
                1,
            );
        }
        let (stroke_label, stroke, stroke_min, stroke_max) = sel.stroke_measure();
        for (action, name, value, min, max) in [
            (
                Action::StrokeWidth,
                stroke_label,
                stroke,
                stroke_min,
                stroke_max,
            ),
            (Action::BlurStrength, "Размытие", sel.blur, 3, 40),
        ] {
            if let Some(track) = Self::editor_slider(sel.tool, popover, sf, action) {
                let title = Rect::new(popover.x + s(13), track.y, s(99), track.h);
                label(dc, title, name, s(12), false, colors.ink, false);
                ui::slider(dc, track, (value - min) as f64 / (max - min) as f64, sf);
                label(
                    dc,
                    Rect::new(track.right() + s(8), track.y, s(38), track.h),
                    &format!("{} px", value),
                    s(11),
                    false,
                    colors.muted,
                    false,
                );
            }
        }
    }

    fn paint_settings(&self, dc: HDC, area: Rect) {
        use crate::settings::{self, View};
        let view = View {
            section: self.settings_section,
            clip: self.clip_available,
            config: &self.config,
            capture: self.capture_hotkey,
            pin: self.pin_hotkey,
            listen: self.listen,
            hook_ok: self.hook_ok,
            snipping_label: self.snipping_status.label(),
            snipping_blocked: self.snipping_status == crate::snipping::Status::Blocked,
            hover: self.settings_action(self.hover, area),
            status: &self.settings_status,
            update: &self.update.label(),
            version: env!("CARGO_PKG_VERSION"),
        };
        if let Some(frame) = settings::render(&view, area.w.max(1) as u32, area.h.max(1) as u32) {
            let frame = ui::frame_from_rgba(frame);
            blit(dc, &frame, area);
        }
    }

    fn paint_recorder(&self, dc: HDC, area: Rect) {
        let colors = srez_ui::current_palette();
        let sf = self.bar_scale;
        let s = |x| ui::scale(sf, x);
        if let Some(scroll) = &self.scroll {
            round(dc, area.inset(1), s(8), colors.paper, colors.rule);
            fill(dc, Rect::new(s(15), s(42), area.w - s(30), 1), colors.rule);
            label(
                dc,
                Rect::new(s(15), s(9), s(430), s(29)),
                scroll.status,
                s(13),
                true,
                colors.ink,
                false,
            );
            let dimensions = format!("{} × {}", scroll.frames.width(), scroll.frames.height());
            label(
                dc,
                Rect::new(s(372), s(48), s(72), s(32)),
                &dimensions,
                s(11),
                false,
                colors.muted,
                true,
            );
            for button in self.record_layout() {
                button.paint(dc, self.hover, sf);
            }
            return;
        }
        let Some(rec) = self.record.as_ref() else {
            return;
        };
        round(dc, area.inset(1), s(8), colors.paper, colors.rule);
        fill(dc, Rect::new(s(103), s(12), 1, s(26)), colors.rule);
        let dot = Rect::new(s(14), s(21), s(8), s(8));
        let color = if rec.started.is_some() && !rec.stopping {
            colors.danger
        } else {
            colors.muted
        };
        round(dc, dot, s(4), color, color);
        let token = if rec.stopping {
            "Сохранение…".to_owned()
        } else {
            rec.started.map_or_else(
                || "Запуск…".into(),
                |time| stamp(time.elapsed().as_secs_f64(), false),
            )
        };
        label(
            dc,
            Rect::new(s(29), s(7), s(72), s(36)),
            &token,
            s(13),
            true,
            colors.ink,
            false,
        );
        for button in self.record_layout() {
            button.paint(dc, self.hover, sf);
        }
    }

    fn paint_preview(&self, dc: HDC, area: Rect) {
        let colors = srez_ui::current_palette();
        let sf = self.preview_scale;
        let s = |x| ui::scale(sf, x);
        let r = |x, y, w, h| Rect::new(s(x), s(y), s(w), s(h));
        let Some(view) = self.preview.as_ref() else {
            return;
        };
        fill(dc, area, colors.paper);
        outline(dc, area, colors.rule, 1);
        label(
            dc,
            r(21, 6, 630, 48),
            "Экспорт записи",
            s(23),
            true,
            colors.ink,
            false,
        );
        fill(dc, r(0, 55, PREVIEW_WIDTH, 1), colors.rule);

        let picture = r(21, 68, 676, 235);
        round(dc, picture, s(8), colors.field, colors.rule);
        if let Some(poster) = view.poster.as_ref() {
            let factor = (f64::from(picture.w - s(12)) / f64::from(poster.w))
                .min(f64::from(picture.h - s(12)) / f64::from(poster.h));
            blit(
                dc,
                poster,
                center(
                    picture,
                    (f64::from(poster.w) * factor) as i32,
                    (f64::from(poster.h) * factor) as i32,
                ),
            );
        } else {
            label(
                dc,
                picture,
                if view.poster_pending {
                    "Загружаем кадр…"
                } else {
                    "Открой запись в плеере"
                },
                s(13),
                false,
                colors.muted,
                true,
            );
        }

        let (buttons, bar) = self.preview_layout();
        let a = bar.x + (bar.w as f64 * (view.clip.from / view.record.elapsed)) as i32;
        let b = bar.x + (bar.w as f64 * (view.clip.to / view.record.elapsed)) as i32;
        let middle = bar.y + bar.h / 2;
        label(
            dc,
            r(22, 312, 183, 23),
            "Фрагмент записи",
            s(13),
            true,
            colors.ink,
            false,
        );
        let times = format!(
            "{}  —  {}",
            stamp(view.clip.from, true),
            stamp(view.clip.to, true)
        );
        label(dc, r(563, 313, 134, 23), &times, s(12), false, colors.muted, true);
        round(
            dc,
            Rect::new(bar.x, middle - s(4), bar.w, s(8)),
            s(4),
            colors.wash,
            colors.rule,
        );
        if b > a {
            round(
                dc,
                Rect::new(a, middle - s(4), b - a, s(8)),
                s(4),
                colors.tint,
                colors.accent,
            );
        }
        for x in [a, b] {
            round(
                dc,
                Rect::new(x - s(5), middle - s(11), s(10), s(22)),
                s(4),
                colors.white,
                colors.accent,
            );
            fill(dc, Rect::new(x, middle - s(5), 1, s(10)), colors.accent);
        }
        let profile = view.profile();
        let meta = format!(
            "{} × {} · {} FPS · {}",
            profile.w,
            profile.h,
            profile.fps,
            stamp(view.clip.duration(), true)
        );
        label(dc, r(454, 390, 243, 30), &meta, s(12), false, colors.muted, true);

        fill(dc, r(21, 435, 676, 1), colors.rule);
        label(dc, r(22, 451, 83, 31), "Формат", s(13), true, colors.ink, false);
        label(
            dc,
            r(268, 451, 88, 31),
            "Качество",
            s(13),
            true,
            colors.ink,
            false,
        );
        round(dc, r(109, 448, 128, 37), s(7), colors.field, colors.rule);
        round(dc, r(359, 448, 318, 37), s(7), colors.field, colors.rule);
        fill(dc, r(0, 511, PREVIEW_WIDTH, PREVIEW_HEIGHT - 511), colors.field);
        fill(dc, r(0, 511, PREVIEW_WIDTH, 1), colors.rule);
        let status = if !view.status.is_empty() {
            view.status.as_str()
        } else {
            view.record
                .note
                .as_deref()
                .unwrap_or("Исходный MP4 уже сохранён")
        };
        label(
            dc,
            r(21, 536, 369, 41),
            status,
            s(12),
            false,
            if view.busy { colors.accent } else { colors.muted },
            false,
        );
        for button in buttons {
            button.paint(dc, self.hover, sf);
        }
    }
}

fn stamp(time: f64, tenths: bool) -> String {
    let n = (time.max(0.) * 10.).round() as u64;
    let (minutes, seconds) = (n / 600, n / 10 % 60);
    if tenths {
        format!("{minutes:02}:{seconds:02}.{}", n % 10)
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}
fn draw_mark_preview(dc: HDC, mark: &Mark, sel: &Selection, dirty: Rect) {
    let point = |p| sel.project_point(p);
    let scale = sel.image_scale().0;
    let width = |w: u32| (w as f32 * scale).round().max(1.) as i32;
    match mark {
        Mark::Pen(points, c, w) => {
            for pair in points.windows(2) {
                line(dc, point(pair[0]), point(pair[1]), *c, width(*w));
            }
        }
        Mark::Highlight(..) => {
            if let Some(base) = &sel.rendered {
                let viewport = dirty.intersect(sel.target);
                if viewport.w == 0 || viewport.h == 0 {
                    return;
                }
                let pixels = Rect::between(
                    sel.edit_point(Point::new(viewport.x, viewport.y)),
                    sel.edit_point(Point::new(viewport.right(), viewport.bottom())),
                )
                .inset(-2);
                let area = pixels.intersect(mark_bounds(mark)).intersect(base.bounds());
                if area.w > 0 && area.h > 0 {
                    let mut tile = base.crop(area);
                    let mut draft = mark.clone();
                    draft.translate(-area.x, -area.y);
                    capture::paint_mark(&mut tile, &draft);
                    blit(dc, &tile, sel.project_rect(area));
                }
            }
        }
        Mark::Line(a, b, c, w) => line(dc, point(*a), point(*b), *c, width(*w)),
        Mark::Arrow(a, b, c, w) => {
            let (a, b) = (point(*a), point(*b));
            line(dc, a, b, *c, width(*w));
            let (x, y) = ((b.x - a.x) as f64, (b.y - a.y) as f64);
            let length = x.hypot(y);
            if length > 2.0 {
                let (ux, uy) = (x / length, y / length);
                let h = (length * 0.4).min((9 + *w * 2) as f64 * scale as f64);
                for side in [-0.48, 0.48] {
                    line(
                        dc,
                        b,
                        Point::new(
                            b.x + (-ux * h + uy * h * side) as i32,
                            b.y + (-uy * h - ux * h * side) as i32,
                        ),
                        *c,
                        width(*w),
                    );
                }
            }
        }
        Mark::Box(r, c, w) => {
            if r.w > 1 && r.h > 1 {
                outline(dc, sel.project_rect(*r), *c, width(*w));
            }
        }
        Mark::Ellipse(r, c, w) => {
            if r.w > 1 && r.h > 1 {
                ellipse(dc, sel.project_rect(*r), *c, width(*w), None);
            }
        }
        Mark::Badge(p, number, tint) => {
            let radius = capture::badge_radius(*number);
            let area = Rect::new(p.x - radius, p.y - radius, radius * 2, radius * 2);
            unsafe {
                let saved = SaveDC(dc);
                let target = sel.target;
                IntersectClipRect(dc, target.x, target.y, target.right(), target.bottom());
                badge(dc, sel.project_rect(area), *number, *tint);
                RestoreDC(dc, saved);
            }
        }
        Mark::Blur(r, _) | Mark::Mask(r) => {
            if r.w > 1 && r.h > 1 {
                outline(dc, sel.project_rect(*r), ACCENT, 2);
            }
        }
        Mark::BlurBrush(points, w, _) => {
            if let Some(last) = points.last() {
                let p = point(*last);
                let r = width(*w) / 2;
                unsafe {
                    let pen = CreatePen(PS_SOLID, 1, color(ACCENT));
                    let op = SelectObject(dc, pen);
                    let ob = SelectObject(dc, GetStockObject(NULL_BRUSH));
                    Ellipse(dc, p.x - r, p.y - r, p.x + r, p.y + r);
                    SelectObject(dc, ob);
                    SelectObject(dc, op);
                    DeleteObject(pen);
                }
            }
        }
        Mark::Text(..) => {}
    }
}

fn slider_row(tool: Tool, action: Action) -> Option<i32> {
    match (tool, action) {
        (Tool::BlurBrush, Action::BlurStrength) => Some(1),
        (Tool::Blur, Action::BlurStrength) => Some(0),
        (
            Tool::Pen
            | Tool::Highlight
            | Tool::Line
            | Tool::Arrow
            | Tool::Box
            | Tool::Ellipse
            | Tool::BlurBrush,
            Action::StrokeWidth,
        ) => Some(0),
        _ => None,
    }
}

/// The selection frame, outside the selected area. Each stretch is black over a light picture and
/// white over a dark one, judged by the picture just inside the edge: a line of one colour was lost
/// on a screen of that colour, and inverting the pixels gives grey on grey.
fn contrast_outline(dc: HDC, shot: &Frame, target: Rect, line: i32, step: i32) {
    let light = |area: Rect| {
        let area = shot.bounds().intersect(area);
        if area.w <= 0 || area.h <= 0 {
            return false;
        }
        let (mut sum, mut count) = (0u64, 0u64);
        for y in area.y..area.bottom() {
            let row = (y * shot.w + area.x) as usize * 4;
            for p in shot.data[row..row + area.w.max(0) as usize * 4].chunks_exact(4) {
                // BGRA
                sum += (u64::from(p[2]) * 54 + u64::from(p[1]) * 183 + u64::from(p[0]) * 19) >> 8;
                count += 1;
            }
        }
        count > 0 && sum / count >= 150
    };
    let paint = |edge: Rect, inside: Rect| {
        let c = if light(inside) { srez_ui::GRAPHITE } else { srez_ui::WHITE };
        fill(dc, edge, c);
    };
    // At the edge of the screen there is no room outside, and the line moves in.
    let frame = target.inset(-line).intersect(shot.bounds());
    let mut x = frame.x;
    while x < frame.right() {
        let w = step.min(frame.right() - x);
        paint(Rect::new(x, frame.y, w, line), Rect::new(x, frame.y + line, w, line));
        paint(
            Rect::new(x, frame.bottom() - line, w, line),
            Rect::new(x, frame.bottom() - 2 * line, w, line),
        );
        x += w;
    }
    let mut y = frame.y + line;
    while y < frame.bottom() - line {
        let h = step.min(frame.bottom() - line - y);
        paint(Rect::new(frame.x, y, line, h), Rect::new(frame.x + line, y, line, h));
        paint(
            Rect::new(frame.right() - line, y, line, h),
            Rect::new(frame.right() - 2 * line, y, line, h),
        );
        y += h;
    }
}
