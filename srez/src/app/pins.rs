#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use crate::ui::{Button, Icon, Style};

const BAR: i32 = 37;
const FOOT: i32 = 38;
const EDGE: i32 = 12;

#[derive(Clone, Copy, PartialEq, Eq)]
enum PinAction {
    Close,
    Edit,
    Copy,
    Reset,
    Minus,
    Plus,
}

pub(super) enum PinDrag {
    Move { cursor: Point, start: Rect },
    Resize { cursor: Point, start: Rect },
    Pan { cursor: Point, start: Point },
}

pub(super) struct Pin {
    pub frame: Rc<Frame>,
    pub zoom: f64,
    pub pan: Point,
    pub drag: Option<PinDrag>,
    pub hover: Point,
}
impl Pin {
    fn new(frame: Rc<Frame>) -> Self {
        Self {
            frame,
            zoom: 1.,
            pan: Point::default(),
            drag: None,
            hover: Point::new(-1, -1),
        }
    }
    fn content(area: Rect) -> Rect {
        Rect::new(0, BAR, area.w, (area.h - BAR - FOOT).max(1))
    }
    fn image_rect(&self, area: Rect) -> Rect {
        let c = Self::content(area);
        let factor =
            (c.w as f64 / self.frame.w as f64).min(c.h as f64 / self.frame.h as f64) * self.zoom;
        let w = (self.frame.w as f64 * factor).round().max(1.) as i32;
        let h = (self.frame.h as f64 * factor).round().max(1.) as i32;
        let x = (w - c.w).max(0) / 2;
        let y = (h - c.h).max(0) / 2;
        center(c, w, h).offset(self.pan.x.clamp(-x, x), self.pan.y.clamp(-y, y))
    }
}

fn actions(area: Rect) -> [(Rect, PinAction, Icon); 6] {
    let bottom = area.bottom() - FOOT + 4;
    [
        (Rect::new(8, bottom, 29, 29), PinAction::Minus, Icon::Minus),
        (Rect::new(89, bottom, 29, 29), PinAction::Plus, Icon::Plus),
        (Rect::new(125, bottom, 29, 29), PinAction::Reset, Icon::Fit),
        (
            Rect::new(area.w - 118, 4, 30, 29),
            PinAction::Copy,
            Icon::Copy,
        ),
        (
            Rect::new(area.w - 82, 4, 40, 29),
            PinAction::Edit,
            Icon::Pen,
        ),
        (
            Rect::new(area.w - 36, 4, 29, 29),
            PinAction::Close,
            Icon::Close,
        ),
    ]
}

impl App {
    pub(super) fn pin(&mut self, frame: Rc<Frame>) {
        let (_, _, work) = monitor(cursor());
        let ratio = (f64::from(work.w) * 0.46 / f64::from(frame.w))
            .min(f64::from(work.h) * 0.55 / f64::from(frame.h))
            .min(1.0);
        let w = (frame.w as f64 * ratio).round().max(252.) as i32;
        let h = (frame.h as f64 * ratio).round().max(96.) as i32 + BAR + FOOT;
        let inset = 24 + ((self.pins.len() % 7) as i32 * 18);
        let rect = Rect::new(work.right() - w - inset, work.bottom() - h - inset, w, h);
        let window = unsafe {
            make(
                "Срез · Закреплённый снимок",
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                rect,
            )
        };
        if !window.is_null() {
            self.pins.insert(window as isize, Pin::new(frame));
            place(window, rect, true);
        }
    }

    pub(super) fn pin_press(&mut self, window: HWND, p: Point) {
        let area = client(window);
        if let Some((_, action, _)) = actions(area).into_iter().find(|(r, ..)| r.contains(p)) {
            match action {
                PinAction::Close => {
                    self.pins.remove(&(window as isize));
                    unsafe {
                        DestroyWindow(window);
                    }
                }
                PinAction::Edit => self.edit_pin(window),
                PinAction::Copy => self.copy_pin(window),
                PinAction::Reset => {
                    if let Some(pin) = self.pins.get_mut(&(window as isize)) {
                        pin.zoom = 1.;
                        pin.pan = Point::default();
                        invalidate(window);
                    }
                }
                PinAction::Minus => self.pin_zoom(window, false, None),
                PinAction::Plus => self.pin_zoom(window, true, None),
            }
            return;
        }
        let Some(pin) = self.pins.get_mut(&(window as isize)) else {
            return;
        };
        let pos = cursor();
        let start = window_area(window);
        let corner = Rect::new(area.w - EDGE, area.h - EDGE, EDGE, EDGE);
        pin.drag = if corner.contains(p) {
            Some(PinDrag::Resize { cursor: pos, start })
        } else if p.y < BAR || pin.zoom <= 1. {
            Some(PinDrag::Move { cursor: pos, start })
        } else {
            Some(PinDrag::Pan {
                cursor: pos,
                start: pin.pan,
            })
        };
        unsafe {
            SetCapture(window);
        }
    }

    pub(super) fn pin_motion(&mut self, window: HWND, p: Point) {
        let Some(pin) = self.pins.get_mut(&(window as isize)) else {
            return;
        };
        if pin.hover == p && pin.drag.is_none() {
            return;
        }
        pin.hover = p;
        let now = cursor();
        let delta = |start: Point| Point::new(now.x - start.x, now.y - start.y);
        let (_, _, work) = monitor(now);
        match pin.drag {
            Some(PinDrag::Move { cursor, start }) => {
                let d = delta(cursor);
                place(window, start.offset(d.x, d.y), true);
            }
            Some(PinDrag::Resize { cursor, start }) => {
                let d = delta(cursor);
                let width = (start.w + d.x).clamp(246, (work.right() - start.x).max(246));
                let height = (start.h + d.y).clamp(
                    BAR + FOOT + 74,
                    (work.bottom() - start.y).max(BAR + FOOT + 74),
                );
                place(window, Rect::new(start.x, start.y, width, height), true);
            }
            Some(PinDrag::Pan { cursor, start }) => {
                let d = delta(cursor);
                let c = Pin::content(client(window));
                let img = pin.image_rect(client(window));
                let max_x = (img.w - c.w).max(0) / 2;
                let max_y = (img.h - c.h).max(0) / 2;
                pin.pan = Point::new(
                    (start.x + d.x).clamp(-max_x, max_x),
                    (start.y + d.y).clamp(-max_y, max_y),
                );
            }
            None => {}
        }
        invalidate(window);
    }

    pub(super) fn pin_zoom(&mut self, window: HWND, grow: bool, focus: Option<Point>) {
        let Some(pin) = self.pins.get_mut(&(window as isize)) else {
            return;
        };
        let area = client(window);
        let before = pin.image_rect(area);
        let content = Pin::content(area);
        let target = focus
            .filter(|p| content.contains(*p))
            .unwrap_or(Point::new(content.w / 2, content.y + content.h / 2));
        pin.zoom = (pin.zoom * if grow { 1.25 } else { 0.8 }).clamp(0.35, 8.);
        let after = pin.image_rect(area);
        let rx = (target.x - before.x) as f64 / before.w.max(1) as f64;
        let ry = (target.y - before.y) as f64 / before.h.max(1) as f64;
        pin.pan.x += target.x - after.x - (rx * after.w as f64).round() as i32;
        pin.pan.y += target.y - after.y - (ry * after.h as f64).round() as i32;
        let limit = (after.w - content.w).max(0) / 2;
        pin.pan.x = pin.pan.x.clamp(-limit, limit);
        let limit = (after.h - content.h).max(0) / 2;
        pin.pan.y = pin.pan.y.clamp(-limit, limit);
        invalidate(window);
    }

    pub(super) fn copy_pin(&self, window: HWND) {
        if let Some(pin) = self.pins.get(&(window as isize)) {
            if let Err(error) = copy_image(self.service, &pin.frame) {
                self.notice(&error);
            }
        }
    }

    pub(super) fn edit_pin(&mut self, window: HWND) {
        if self.record.is_some() || self.scroll.is_some() || self.selection.is_some() {
            self.notice("Сначала заверши текущий захват.");
            return;
        }
        let Some(pin) = self.pins.get(&(window as isize)) else {
            return;
        };
        let frame = pin.frame.clone();
        let (_, _, work) = monitor(cursor());
        hide(window);
        self.show_capture();
        let Some(sel) = self.selection.as_mut() else {
            place(window, window_area(window), true);
            return;
        };
        let factor = (f64::from(work.w - 100) / f64::from(frame.w))
            .min(f64::from(work.h - 170) / f64::from(frame.h))
            .clamp(0.02, 1.0);
        let area = center(
            work,
            (frame.w as f64 * factor).round() as i32,
            (frame.h as f64 * factor).round() as i32,
        );
        sel.set_mode(Mode::Edit);
        sel.target = area.offset(-sel.desk.x, -sel.desk.y);
        sel.pin_target = Some(window as isize);
        sel.pixels = Some((*frame).clone());
        sel.render();
        invalidate(self.overlay);
    }

    pub(super) fn paint_pin(&self, dc: HDC, area: Rect, pin: &Pin) {
        let colors = srez_ui::current_palette();
        fill(dc, area, colors.paper);
        label(
            dc,
            Rect::new(11, 0, area.w - 135, BAR),
            "Снимок",
            13,
            true,
            colors.ink,
            false,
        );
        fill(dc, Rect::new(0, area.bottom() - FOOT, area.w, 1), colors.rule);
        let c = Pin::content(area);
        fill(dc, c, colors.channel);
        unsafe {
            let state = SaveDC(dc);
            IntersectClipRect(dc, c.x, c.y, c.right(), c.bottom());
            blit(dc, &pin.frame, pin.image_rect(area));
            RestoreDC(dc, state);
        }
        fill(dc, Rect::new(0, BAR - 1, area.w, 1), colors.rule);
        for (r, action, icon) in actions(area) {
            let style = match action {
                PinAction::Edit => Style::Primary,
                PinAction::Close => Style::Plain,
                _ => Style::Quiet,
            };
            let button = Button::new(r, Action::Close, "", Some(icon), style);
            button.paint(dc, pin.hover, 1.);
        }
        let shown = (pin.image_rect(area).w as f64 / pin.frame.w as f64 * 100.).round();
        let scale = Rect::new(39, area.bottom() - FOOT + 4, 48, 29);
        label(
            dc,
            scale,
            &format!("{}%", shown as i32),
            12,
            true,
            colors.muted,
            true,
        );
        outline(dc, area, colors.rule, 1);
        let grip = Rect::new(
            area.right() - EDGE - 1,
            area.bottom() - EDGE - 1,
            EDGE + 1,
            EDGE + 1,
        );
        fill(dc, grip, colors.paper);
        let corner = Point::new(area.right() - 3, area.bottom() - 3);
        for size in [4, 8] {
            line(
                dc,
                Point::new(corner.x - size, corner.y),
                Point::new(corner.x, corner.y - size),
                colors.muted,
                1,
            );
        }
    }
}
