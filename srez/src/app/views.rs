#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use crate::ui::{Button, Icon, Style, ToolGroup};
use srez_ui::{
    CAPTURE_BAR_HEIGHT as BAR_HEIGHT, CAPTURE_BUTTON_HEIGHT, CAPTURE_INSET, CAPTURE_SELECTION_GAP,
};
use windows_sys::Win32::Graphics::Gdi::HDC;

const CAPTURE_WIDTH: i32 = 360;
const EDIT_WIDTH: i32 = 526;
const VIDEO_WIDTH: i32 = 282;
const GROUP_WIDTH: i32 = 49;
const TOOL_WIDTH: i32 = 32;
const OPTIONS_WIDTH: i32 = 286;
const MENU_GAP: i32 = 7;

const GROUPS: [(i32, ToolGroup); 3] = [
    (41, ToolGroup::Brushes), (128, ToolGroup::Shapes), (180, ToolGroup::Redaction),
];

fn settings_top(menu: EditorMenu) -> i32 {
    40 + match menu { EditorMenu::Tools(group) => 31 * group.tools().len() as i32, _ => 0 }
}
fn slider_top(menu: EditorMenu, tool: Tool) -> i32 {
    settings_top(menu) + if tool.has_color() { 49 } else { 0 }
}
fn menu_height(menu: EditorMenu, tool: Option<Tool>) -> i32 {
    match menu {
        EditorMenu::More => 172,
        EditorMenu::Video => 141,
        _ => tool.map_or(48, |t| slider_top(menu,t) +
            30 * (i32::from(t.width_limits().is_some()) + i32::from(t.has_strength())) + 8)
    }
}

pub(super) const PREVIEW_WIDTH: i32 = 718;
pub(super) const PREVIEW_HEIGHT: i32 = 598;
pub(super) const RECORDER_WIDTH: i32 = 246;
pub(super) const RECORDER_HEIGHT: i32 = 44;

impl App {
    pub(super) fn overlay_position(&self, sel: &Selection) -> (Rect, Rect, f32) {
        let anchored = sel.editing() || sel.area_ready();
        let width = if sel.previewing { 480 }
            else if sel.editing() { EDIT_WIDTH }
            else if sel.area_ready() && sel.mode == Mode::Video { VIDEO_WIDTH }
            else if sel.area_ready() { 186 }
            else { CAPTURE_WIDTH };
        let height = if sel.previewing { 362 } else { BAR_HEIGHT };
        let editor_screen = || {
            let global = sel.target.offset(sel.desk.x, sel.desk.y);
            let (_, screen, _) =
                monitor(Point::new(global.x + global.w / 2, global.y + global.h / 2));
            screen.offset(-sel.desk.x, -sel.desk.y)
        };
        let screen = sel.toolbar_position.map_or_else(
            || {
                if anchored {
                    editor_screen()
                } else {
                    sel.panel_monitor
                }
            },
            |(_, screen)| screen,
        );
        // Fit a popover on at least one side without moving the toolbar when it opens.
        let placement_height = if !sel.previewing && (sel.editing() || sel.area_ready() && sel.mode == Mode::Video) {
            height + 2 * (220 + MENU_GAP)
        } else { height };
        let sf = sel
            .scale
            .min((screen.w - 16).max(1) as f32 / width.max(CAPTURE_WIDTH) as f32)
            .min((screen.h - 16).max(1) as f32 / placement_height as f32);
        let s = |x| ui::scale(sf, x);
        if sel.previewing {
            return (center(screen, s(width), s(height)), screen, sf);
        }
        let position = capture::placed_toolbar(
            anchored.then_some(sel.target),
            screen,
            (s(width), s(height)),
            s(CAPTURE_SELECTION_GAP),
            sel.toolbar_position.map(|(position, _)| position),
        );
        (position, screen, sf)
    }

    // The mode bar and the command bar share geometry for painting and hit testing.
    // The editor menu is always anchored to the command bar.
    pub(super) fn mode_bar(sel: &Selection, panel: Rect, bounds: Rect, sf: f32) -> Option<Rect> {
        if sel.previewing || sel.editor_menu.is_some() || sel.pin_target.is_some() || !(sel.editing() || sel.area_ready()) {
            return None;
        }
        let s = |d| ui::scale(sf, d);
        let w = s(CAPTURE_WIDTH);
        let h = s(BAR_HEIGHT);
        let visible = sel.target.intersect(bounds);
        let x = (visible.x + (visible.w - w) / 2)
            .clamp(bounds.x, (bounds.right() - w).max(bounds.x));
        let positions = [
            visible.y - s(BAR_HEIGHT + 30),
            visible.bottom() + s(CAPTURE_SELECTION_GAP),
            bounds.y + s(8),
            bounds.bottom() - h - s(8),
        ];
        positions.into_iter().find_map(|y| {
            let r = Rect::new(x, y, w, h);
            (y >= bounds.y && r.bottom() <= bounds.bottom()
                && (r.bottom() + s(4) <= panel.y || y >= panel.bottom() + s(4))).then_some(r)
        })
    }

    pub(super) fn overlay_layout(&self, sel: &Selection) -> (Rect, Vec<Button>) {
        let (panel, bounds, sf) = self.overlay_position(sel);
        let s = |x| ui::scale(sf, x);
        let mut buttons = Vec::new();
        let active = |selected| if selected { Style::Active } else { Style::Plain };
        let mut add = |bar: Rect, x, w, action, title, icon, style| {
            let r = Rect::new(
                bar.x + s(x), bar.y + s(CAPTURE_INSET), s(x+w)-s(x), s(CAPTURE_BUTTON_HEIGHT),
            );
            buttons.push(Button::new(r, action, title, icon, style));
        };
        if sel.previewing {
            let item = |x,y,w| Rect::new(panel.x + s(x), panel.y + s(y), s(w), s(32));
            return (panel, vec![
                Button::new(item(442,6,32), Action::PreviewShot, "", Some(Icon::Close), Style::Plain),
                Button::new(item(164,318,112), Action::PreviewShot, "Разметка", Some(Icon::Pen), Style::Plain),
                Button::new(item(281,318,32), Action::SaveShot, "", Some(Icon::Save), Style::Plain),
                Button::new(item(318,318,146), Action::CopyShot, "Копировать", Some(Icon::Copy), Style::Primary),
            ]);
        }
        let ready = sel.editing() || sel.area_ready();
        if let Some(bar) = Self::mode_bar(sel, panel, bounds, sf).or_else(|| (!ready).then_some(panel)) {
            let photo = matches!(sel.mode, Mode::Edit | Mode::Shot);
            add(bar, 6, 89, Action::Edit, "Снимок", Some(Icon::Shot), active(photo));
            add(bar, 99, 89, Action::Video, "Запись", Some(Icon::Video), active(sel.mode == Mode::Video));
            let scope = match sel.mode {
                Mode::Scroll => "Длинный",
                Mode::Shot => "В буфер",
                _ => "Область",
            };
            add(bar, 197, 86, if ready { Action::ResetRegion } else { Action::AreaMenu },
                scope, Some(Icon::Crop), Style::Plain);
            add(bar, 283, 32, Action::FullMonitor, "", Some(Icon::Screen), Style::Plain);
            add(bar, 322, 32, Action::Close, "", Some(Icon::Close), Style::Plain);
        }
        if sel.editing() {
            let pinned = sel.pin_target.is_some();
            if pinned {
                add(panel, 6, 32, Action::Close, "", Some(Icon::Close), Style::Plain);
            } else {
                add(panel, 6, 32, Action::MoveRegion, "", Some(Icon::MoveRegion), active(sel.move_region));
            }
            for (x, group) in GROUPS {
                let tool = sel.tools.last(group);
                let current = !sel.move_region && sel.tool.group() == Some(group);
                let open = sel.editor_menu == Some(EditorMenu::Tools(group));
                add(panel, x, TOOL_WIDTH, Action::Tool(tool), "", Some(tool.into()), active(current));
                add(panel, x + TOOL_WIDTH, GROUP_WIDTH - TOOL_WIDTH,
                    Action::EditorMenu(EditorMenu::Tools(group)), "", Some(Icon::Chevron), active(open));
            }
            add(panel, 93, 32, Action::Tool(Tool::Arrow), "", Some(Icon::Arrow),
                active(!sel.move_region && sel.tool == Tool::Arrow));
            add(panel, 244, 32, Action::Undo, "", Some(Icon::Undo), Style::Plain);
            add(panel, 279, 32, Action::EditorMenu(EditorMenu::More), "", Some(Icon::More),
                active(sel.editor_menu == Some(EditorMenu::More)));
            add(panel, 326, 32, Action::PreviewShot, "", Some(Icon::Eye), Style::Plain);
            add(panel, 361, 32, Action::SaveShot, "", Some(Icon::Save), Style::Plain);
            add(panel, 396, 124, if pinned { Action::Pin } else { Action::CopyShot },
                if pinned { "Готово" } else { "Копировать" },
                Some(if pinned { Icon::Confirm } else { Icon::Copy }), Style::Primary);
        } else if sel.area_ready() {
            if sel.mode == Mode::Video {
                add(panel, 6, 32, Action::Mic, "", Some(if sel.mic { Icon::Mic } else { Icon::Muted }), active(sel.mic));
                add(panel, 41, 32, Action::Sound, "", Some(if sel.sound { Icon::Sound } else { Icon::Silent }), active(sel.sound));
                add(panel, 89, 151, Action::Start, "Начать запись", Some(Icon::Record), Style::Primary);
                add(panel, 244, 32, Action::EditorMenu(EditorMenu::Video), "", Some(Icon::More),
                    active(sel.editor_menu == Some(EditorMenu::Video)));
            } else {
                add(panel, 6, 174, Action::BeginScroll, "Снять страницу", Some(Icon::Scroll), Style::Primary);
            }
        }
        if let Some((popover, menu)) = Self::editor_popover(sel, panel, bounds, sf) {
            // Menus paint over the desktop, and their buttons get first hit priority.
            let mut menu_buttons = self.editor_menu_buttons(sel, popover, menu, sf);
            menu_buttons.append(&mut buttons);
            buttons = menu_buttons;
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
        let anchor = match menu {
            EditorMenu::Tools(group) => GROUPS.into_iter().find(|&(_,g)| g == group)?.0 + 40,
            EditorMenu::More | EditorMenu::Appearance => 295,
            EditorMenu::Video => 260,
        };
        let w = s(OPTIONS_WIDTH);
        let h = s(menu_height(menu, sel.options_tool(menu)));
        let gap=s(MENU_GAP);
        let x=(panel.x+s(anchor)-w/2).clamp(bounds.x,(bounds.right()-w).max(bounds.x));
        let above=Rect::new(x,panel.y-gap-h,w,h);
        let below=Rect::new(x,panel.bottom()+gap,w,h);
        let fits=|r:Rect| r.intersect(bounds)==r;
        let selection_overlap=|r: Rect| {
            let r = r.intersect(sel.target.inset(-s(5)));
            r.w as i64 * r.h as i64
        };
        let popup = match (fits(above),fits(below)) {
            (true,true) if selection_overlap(above) < selection_overlap(below) => above,
            (_,true) => below,
            (true,false) => above,
            _ => Rect::new(x,(panel.bottom()+gap).min(bounds.bottom()-h).max(bounds.y),w,h),
        };
        Some((popup, menu))
    }

    fn editor_menu_buttons(
        &self, sel: &Selection, popover: Rect, menu: EditorMenu, sf: f32,
    ) -> Vec<Button> {
        let s = |x| ui::scale(sf, x);
        let item = |x,y,w,h| Rect::new(popover.x+s(x),popover.y+s(y),
            s(x+w)-s(x),s(y+h)-s(y));
        let mut buttons=Vec::new();
        let mut choice=|i:usize, action, caption, checked| {
            buttons.push(Button::new(item(7,32+i as i32*31,272,28),
                action, caption, Some(if checked {Icon::Confirm} else {Icon::Spacer}),
                if checked {Style::Active} else {Style::Plain}));
        };
        match menu {
            EditorMenu::Tools(group) => {
                for (i,&tool) in group.tools().iter().enumerate() {
                    choice(i, Action::ToolOption(tool), tool.name(), sel.tools.last(group)==tool);
                }
            }
            EditorMenu::More => {
                choice(0, Action::Tool(Tool::Text), "Текст", !sel.move_region && sel.tool==Tool::Text);
                choice(1, Action::Tool(Tool::Badge), "Нумерация", !sel.move_region && sel.tool==Tool::Badge);
                choice(2, Action::Pin, if sel.pin_target.is_some() {"Применить к снимку"} else {"Закрепить"}, false);
                if sel.tool.has_color() || sel.tool.has_strength() {
                    choice(3, Action::EditorMenu(EditorMenu::Appearance), "Параметры активного инструмента", false);
                }
            }
            EditorMenu::Video => {
                choice(0,Action::VideoFps(30),"30 кадров/с",sel.fps==30);
                choice(1,Action::VideoFps(60),"60 кадров/с",sel.fps==60);
                choice(2,Action::Cursor,"Показывать курсор",self.config.cursor);
            }
            EditorMenu::Appearance => {}
        }
        if let Some(tool)=sel.options_tool(menu) {
            if tool.has_color(){
                let top=settings_top(menu)+18;
                for (i,color) in capture::COLORS.into_iter().enumerate() {
                    buttons.push(Button::new(item(11+i as i32*33,top,28,28),
                        Action::Color(i),"",None,Style::Swatch(color)));
                }
                buttons.push(Button::new(item(187,top+1,74,26),Action::CustomColor,
                    "Другой…",None,Style::Quiet));
            }
            for action in [Action::StrokeWidth, Action::BlurStrength] {
                if let Some(track)=Self::editor_slider(menu,tool,popover,sf,action){
                    buttons.push(Button::new(track,action,"",None,Style::Plain));
                }
            }
        }
        buttons
    }

    pub(super) fn editor_slider(
        menu: EditorMenu, tool: Tool, popover: Rect, sf: f32, action: Action,
    ) -> Option<Rect> {
        let s=|x|ui::scale(sf,x);
        let row=match action {
            Action::StrokeWidth if tool.width_limits().is_some() => 0,
            Action::BlurStrength if tool.has_strength() => i32::from(tool.width_limits().is_some()),
            _ => return None,
        };
        Some(Rect::new(popover.x+s(127),popover.y+s(slider_top(menu,tool)+row*30),s(102),s(28)))
    }

    pub(super) fn settings_action(&self, p: Point, area: Rect) -> Option<crate::settings::Control> {
        crate::settings::hit(
            self.settings_section,
            self.clip_available,
            self.snipping_status == crate::snipping::Status::Blocked,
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
            "Завершить"
        };
        let stop = Button::new(
            Rect::new(s(111), s(6), s(128), s(32)),
            Action::Stop,
            text,
            Some(Icon::Stop),
            Style::Primary,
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
                item(678, 6, 32, 32),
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
                item(21, 390, 140, 32),
                Action::Play,
                "Смотреть",
                Some(Icon::Play),
                Style::Plain,
            ),
            Button::new(
                item(164, 390, 166, 32),
                Action::Reveal,
                "Открыть папку",
                Some(Icon::Folder),
                Style::Plain,
            ),
            Button::new(
                item(551, 540, 146, 32),
                Action::CopyExport,
                "Копировать",
                Some(Icon::Copy),
                Style::Primary,
            ),
            Button::new(
                item(498, 540, 32, 32),
                Action::SaveExport,
                "",
                Some(Icon::Save),
                Style::Plain,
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
        if let Some(sel) = self.selection.as_ref().filter(|sel| {
            hwnd == self.overlay
                && (sel.anchor.is_some() || sel.region_drag.is_some())
                && !sel.previewing
                && sel.drawing.is_none()
                && sel.live_blur.is_none()
                && sel.rendered.as_ref().is_none_or(|frame| {
                    sel.region_drag.is_some_and(|drag| {
                        (frame.w, frame.h) == (drag.region.w, drag.region.h)
                    })
                })
        }) {
            let mut buffer = sel.drag_buffer.borrow_mut();
            if buffer.is_none() {
                // Fill the top-down BGRA slice once, even if the first paint
                // only touches a few rows. The export source remains separate.
                *buffer = Dib::from_frame(&sel.dim);
            }
            if let Some(buffer) = buffer.as_mut() {
                let rendered = sel.region_drag.and_then(|drag| {
                    sel.rendered.as_ref().map(|frame| (frame, drag.region))
                });
                paint_drag(
                    hwnd,
                    buffer,
                    |pixels, changed| crate::selection::restore(
                        pixels, &sel.dim, &sel.shot, sel.target, rendered, changed,
                    ),
                    |dc, dirty| self.paint_selection(dc, sel, dirty),
                );
                return;
            }
        }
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
                    InputKind::Color(_) => unreachable!(),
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
        let area = sel.shot.bounds();
        let target = sel.target;
        blit(dc, &sel.dim, area);
        if sel.previewing {
            let (panel, buttons) = self.overlay_layout(sel);
            let (_, _, scale) = self.overlay_position(sel);
            let s = |n| ui::scale(scale, n);
            let r = |x,y,w,h| Rect::new(panel.x+s(x), panel.y+s(y), s(w), s(h));
            ui::floating(dc, panel, scale, colors.paper);
            label(dc, r(16, 6, 280, 32), "Срез", s(14), true, colors.ink, false);
            let picture = r(16, 54, 448, 235);
            round(dc, picture, s(5), colors.field, colors.field);
            if let Some(frame) = &sel.rendered {
                let ratio = (picture.w as f32 / frame.w.max(1) as f32)
                    .min(picture.h as f32 / frame.h.max(1) as f32);
                blit(dc, frame, center(picture, (ratio*frame.w as f32) as i32, (ratio*frame.h as f32) as i32));
                label(dc, r(16, 318, 144, 32), &format!("{} × {} · PNG", frame.w, frame.h),
                    s(12), false, colors.muted, false);
            }
            fill(dc, r(1,305,478,1), colors.rule);
            for b in buttons { b.paint(dc, sel.hover, scale); }
            return;
        }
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
        self.paint_selection(dc, sel, dirty);
    }

    fn paint_selection(&self, dc: HDC, sel: &Selection, dirty: Rect) {
        let colors = srez_ui::current_palette();
        let sf = sel.scale;
        let s = |x| ui::scale(sf, x);
        let target = sel.target;
        if target.w > 1 && target.h > 1 {
            outline(dc, target.inset(-s(2)), srez_ui::WHITE, s(2).max(1));
            if let Some(mark) = sel.drawing.as_ref() {
                draw_mark_preview(dc, mark, sel, dirty);
            }
            let shape = sel.editable_shape();
            if let Some(Mark::Blur(r, _)) = sel
                .blur_selection
                .filter(|&i| shape.is_none_or(|(index, _)| i != index))
                .and_then(|i| sel.edits.get(i))
            {
                // During resize the marked pixels stay at the original desktop coordinates.
                let outline_rect = sel.region_drag.map_or_else(
                    || sel.project_rect(*r),
                    |drag| r.offset(drag.region.x, drag.region.y),
                );
                let saved = unsafe { SaveDC(dc) };
                if sel.region_drag.is_some() {
                    unsafe { IntersectClipRect(dc, target.x, target.y, target.right(), target.bottom()); }
                }
                outline(dc, outline_rect.inset(-1), colors.accent, 1);
                unsafe { RestoreDC(dc, saved); }
            }
            if sel.pin_target.is_none()
                && sel.anchor.is_none()
                && sel.drawing.is_none()
                && (sel.editing() || matches!(sel.mode, Mode::Video | Mode::Scroll))
            {
                let d = s(10).max(5);
                for x in [target.x, target.x + target.w / 2, target.right()] {
                    for y in [target.y, target.y + target.h / 2, target.bottom()] {
                        if x == target.x + target.w / 2 && y == target.y + target.h / 2 { continue; }
                        let handle = Rect::new(x - d / 2, y - d / 2, d, d);
                        round(dc, handle.offset(0, 1), s(2), (143,143,143), (143,143,143));
                        round(dc, handle, s(2), srez_ui::WHITE, srez_ui::WHITE);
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
            if sel.pin_target.is_none() && sel.drawing.is_none() {
                let tag = crate::selection::tag(target, sel.shot.bounds(), sf);
                let (width, height) = if sel.mode == Mode::Video {
                    (target.w & !1, target.h & !1)
                } else {
                    (target.w, target.h)
                };
                round(dc, tag, s(5), (40,40,39), (40,40,39));
                label(dc, tag, &format!("{width} × {height}"), s(12), false, srez_ui::WHITE, true);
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
        let (panel, bounds, sf) = self.overlay_position(sel);
        let s = |x| ui::scale(sf, x);
        let menu = Self::editor_popover(sel, panel, bounds, sf);
        let mode_bar = Self::mode_bar(sel, panel, bounds, sf);
        // RectVisible checks the actual GDI clip, not just its bounding box.
        let visible = |r: Rect| unsafe { RectVisible(dc, &win_rect(r.inset(-s(40)))) != 0 };
        if menu.is_none() && !visible(panel) && !mode_bar.is_some_and(visible) {
            return;
        }
        let (_, buttons) = self.overlay_layout(sel);
        ui::floating(dc, panel, sf, colors.paper);
        let divider = |bar: Rect, x| {
            fill(dc, Rect::new(bar.x + s(x), bar.y + s((BAR_HEIGHT - 18) / 2), 1, s(18)), colors.rule);
        };
        if let Some(bar) = mode_bar {
            ui::floating(dc, bar, sf, colors.paper);
        }
        if let Some(bar) = mode_bar.or_else(|| (!(sel.editing() || sel.area_ready())).then_some(panel)) {
            divider(bar, 194);
            divider(bar, 317);
        }
        if sel.editing() {
            divider(panel, 237);
            divider(panel, 318);
        } else if sel.area_ready() && sel.mode == Mode::Video {
            divider(panel, 81);
        }
        if let Some((popover, kind)) = menu {
            round(dc, popover, s(8), colors.paper, colors.rule);
            let name = match kind {
                EditorMenu::Tools(group) => group.label(),
                EditorMenu::Appearance => sel.tool.name(),
                EditorMenu::More => "Разметка",
                EditorMenu::Video => "Параметры записи",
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
        if let Some((popover, kind)) = menu {
            if let Some(tool)=sel.options_tool(kind) {
                Self::paint_appearance(dc, sel, kind, tool, popover, sf);
            }
        }
        if menu.is_some() {
            return;
        }
        let caption = ui::hit(&buttons, sel.hover).and_then(|action| match action {
            Action::PreviewShot => Some("Предпросмотр"),
            Action::AreaMenu => Some("Выбрать способ захвата"),
            Action::Shot => Some("Выделить и скопировать"),
            Action::Edit => Some("Снимок с разметкой"),
            Action::Video => Some("Запись экрана"),
            Action::Mic if sel.mic => Some("Выключить микрофон"),
            Action::Mic => Some("Включить микрофон"),
            Action::Sound if sel.sound => Some("Выключить звук системы"),
            Action::Sound => Some("Включить звук системы"),
            Action::FullMonitor => Some("Весь монитор"),
            Action::ResetRegion => Some("Выделить заново"),
            Action::Scroll => Some("Длинный снимок страницы"),
            Action::RepeatShot => Some("Снять ту же область · R"),
            Action::MovePanel => Some("Перетащить панель"),
            Action::MoveRegion => Some("Переместить область · Пробел"),
            Action::Start => Some("Начать запись · Enter"),
            Action::Tool(tool) | Action::ToolOption(tool) => Some(tool.label()),
            Action::EditorMenu(EditorMenu::Tools(group)) => Some(group.label()),
            Action::EditorMenu(EditorMenu::Appearance) => Some("Параметры инструмента"),
            Action::EditorMenu(EditorMenu::More) => Some("Ещё инструменты"),
            Action::EditorMenu(EditorMenu::Video) => Some("Параметры записи"),
            Action::Pin if sel.pin_target.is_some() => Some("Применить к снимку"),
            Action::Pin => Some("Закрепить поверх окон"),
            Action::Undo => Some("Отменить · Ctrl+Z"),
            Action::SaveShot => Some("Сохранить PNG · Ctrl+S"),
            Action::CopyShot => Some("Копировать · Ctrl+C"),
            Action::CustomColor => Some("Палитра цветов"),
            _ => None,
        });
        if let Some(caption) = caption {
            let bar = mode_bar.filter(|r| r.contains(sel.hover)).unwrap_or(panel);
            let below = bar.bottom() + s(7);
            let y = if below + s(28) <= bounds.bottom() {
                below
            } else {
                (bar.y - s(35)).max(bounds.y)
            };
            let bubble = Rect::new(bar.x + (bar.w - s(204)) / 2, y, s(204), s(28));
            round(dc, bubble, s(6), colors.paper, colors.rule);
            label(dc, bubble, caption, s(12), false, colors.ink, true);
        }
    }

    fn paint_appearance(dc: HDC, sel: &Selection, menu: EditorMenu, tool: Tool, popover: Rect, sf: f32) {
        let colors=srez_ui::current_palette();
        let s=|x| ui::scale(sf,x);
        let space=|x,y,w,h|Rect::new(popover.x+s(x),popover.y+s(y),s(w),s(h));
        let preset=sel.tools.get(tool);
        let top=settings_top(menu);
        if matches!(menu,EditorMenu::Tools(_)) && (tool.has_color() || tool.has_strength()) {
            fill(dc, Rect::new(popover.x+s(12),popover.y+s(top-5),popover.w-s(24),1),colors.rule);
        }
        if tool.has_color() {
            let title=if matches!(tool,Tool::Box|Tool::Ellipse|Tool::Line|Tool::Arrow) {"Цвет контура"} else {"Цвет"};
            label(dc,space(13,top,170,17),title,s(12),false,colors.muted,false);
            if let Some(index)=capture::COLORS.iter().position(|color|*color==preset.color) {
                let at=space(13+index as i32*33,top+20,24,24);
                outline(dc, at, colors.accent, 1);
            } else {
                // A custom color is previewed beside its text label.
                round(dc,space(265,top+24,12,12),s(3),preset.color,colors.rule);
            }
        }
        let dimensions=tool.width_limits().map(|(name,min,max)|(Action::StrokeWidth,name,preset.width,min,max));
        let selected_radius = if tool==Tool::Blur && sel.tool==Tool::Blur {
            sel.blur_selection.and_then(|i| sel.edits.get(i)).and_then(|mark| match mark {
                Mark::Blur(_, radius) => Some(*radius), _ => None,
            })
        } else {None};
        let strength=tool.has_strength().then_some((Action::BlurStrength,"Сила размытия",
            selected_radius.unwrap_or(preset.strength),3,40));
        for (action,name,value,min,max) in dimensions.into_iter().chain(strength) {
            if let Some(track)=Self::editor_slider(menu,tool,popover,sf,action) {
                label(dc,Rect::new(popover.x+s(13),track.y,s(110),track.h),name,s(12),false,colors.ink,false);
                ui::slider(dc,track,(value-min) as f64/(max-min) as f64,sf);
                label(dc,Rect::new(track.right()+s(8),track.y,s(43),track.h),&format!("{value} пкс"),
                    s(11),false,colors.muted,false);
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
            integration_enabled: self.integration_enabled,
            snipping_blocked: self.snipping_status == crate::snipping::Status::Blocked,
            hover: self.settings_action(self.hover, area),
            status: &self.settings_status,
            update: &self.update.label(),
            version: env!("CARGO_PKG_VERSION"),
        };
        let focus = self.settings_focus.filter(|_| unsafe { GetFocus() } == self.settings)
            .and_then(|c| settings::focus_area(self.settings_section, self.clip_available,
                self.snipping_status == crate::snipping::Status::Blocked, c));
        // Keep Windows' system cue if high contrast is on or unavailable.
        let (design_focus, system_focus) = match focus {
            Some(_) if native_window_chrome::system_contrast() == native_window_chrome::Contrast::Standard => (focus, None),
            _ => (None, focus),
        };
        if let Some(frame) = settings::render_focused(&view, area.w.max(1) as u32, area.h.max(1) as u32, design_focus) {
            let frame = ui::frame_from_rgba(frame);
            blit(dc, &frame, area);
        }
        if let Some(srez_ui::Area(x, y, w, h)) = system_focus {
            let px = |x| area.x + x * area.w / settings::WIDTH;
            let py = |y| area.y + y * area.h / settings::HEIGHT;
            let focus = RECT {
                left: px(x + 2),
                top: py(y + 2),
                right: px(x + w - 2),
                bottom: py(y + h - 2),
            };
            unsafe { DrawFocusRect(dc, &focus) };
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
        fill(dc, Rect::new(s(103), s(13), 1, s(18)), colors.rule);
        let dot = Rect::new(s(14), s(17), s(10), s(10));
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
            Rect::new(s(31), s(6), s(70), s(32)),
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
            r(21, 0, 630, 44),
            "Запись экрана",
            s(15),
            true,
            colors.ink,
            false,
        );
        fill(dc, r(0, 44, PREVIEW_WIDTH, 1), colors.rule);

        let picture = r(16, 58, 686, 245);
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
            "Обрезка",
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
            Rect::new(bar.x, middle - s(2), bar.w, s(4)),
            s(4),
            colors.wash,
            colors.rule,
        );
        if b > a {
            round(
                dc,
                Rect::new(a, middle - s(2), b - a, s(4)),
                s(4),
                colors.accent,
                colors.accent,
            );
        }
        for x in [a, b] {
            round(
                dc,
                Rect::new(x - s(7), middle - s(12), s(14), s(24)),
                s(4),
                colors.accent,
                colors.accent,
            );
            fill(dc, Rect::new(x, middle - s(5), 1, s(10)), colors.white);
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
        
        
        fill(dc, r(0, 524, PREVIEW_WIDTH, PREVIEW_HEIGHT - 524), colors.field);
        fill(dc, r(0, 524, PREVIEW_WIDTH, 1), colors.rule);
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
