use ab_glyph::{Font, FontRef, GlyphId, PxScale, ScaleFont, point};
use std::sync::OnceLock;
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, PixmapPaint, Stroke, Transform};

pub type Rgb = (u8, u8, u8);
mod palette;
mod theme;
pub use theme::{current as current_palette, refresh_theme};
#[cfg(windows)]
pub use theme::set_dark_mode;
pub use palette::*;

#[derive(Clone, Copy)]
pub struct Area(pub i32, pub i32, pub i32, pub i32);
impl Area {
    pub fn contains(self, x: i32, y: i32) -> bool {
        (self.0..self.0 + self.2).contains(&x) && (self.1..self.1 + self.3).contains(&y)
    }
}
#[derive(Clone, Copy)]
pub enum Weight {
    Regular,
    Medium,
    Demi,
}

pub const REGULAR_FONT: &[u8] = include_bytes!("../assets/fonts/Inter-400Regular.ttf");
pub const BOLD_FONT: &[u8] = include_bytes!("../assets/fonts/Inter-700Bold.ttf");
const MEDIUM_FONT: &[u8] = include_bytes!("../assets/fonts/Inter-500Medium.ttf");
const SEMIBOLD_FONT: &[u8] = include_bytes!("../assets/fonts/Inter-600SemiBold.ttf");

fn font(weight: Weight) -> &'static FontRef<'static> {
    static REGULAR: OnceLock<FontRef<'static>> = OnceLock::new();
    static MEDIUM: OnceLock<FontRef<'static>> = OnceLock::new();
    static BOLD: OnceLock<FontRef<'static>> = OnceLock::new();
    let (slot, bytes) = match weight {
        Weight::Regular => (&REGULAR, REGULAR_FONT),
        Weight::Medium => (&MEDIUM, MEDIUM_FONT),
        Weight::Demi => (&BOLD, SEMIBOLD_FONT),
    };
    slot.get_or_init(|| FontRef::try_from_slice(bytes).expect("bundled Inter font"))
}

// Inter here is a Latin and Cyrillic subset: other scripts in user paths come from Segoe UI.
#[cfg(windows)]
fn spare(weight: Weight) -> Option<&'static FontRef<'static>> {
    static BYTES: [OnceLock<Option<Vec<u8>>>; 2] = [OnceLock::new(), OnceLock::new()];
    static FACES: [OnceLock<Option<FontRef<'static>>>; 2] = [OnceLock::new(), OnceLock::new()];
    let (slot, name) = match weight {
        Weight::Demi => (1, "seguisb.ttf"),
        _ => (0, "segoeui.ttf"),
    };
    FACES[slot]
        .get_or_init(|| {
            let bytes = BYTES[slot].get_or_init(|| {
                let root = std::path::PathBuf::from(std::env::var_os("SystemRoot")?);
                std::fs::read(root.join("Fonts").join(name)).ok()
            });
            FontRef::try_from_slice(bytes.as_deref()?).ok()
        })
        .as_ref()
}
#[cfg(not(windows))]
fn spare(_: Weight) -> Option<&'static FontRef<'static>> {
    None
}

struct Faces {
    main: &'static FontRef<'static>,
    spare: Option<&'static FontRef<'static>>,
    pixels: f32,
}
impl Faces {
    fn new(weight: Weight, pixels: f32) -> Self {
        Self { main: font(weight), spare: spare(weight), pixels }
    }
    fn pick(&self, ch: char) -> (&'static FontRef<'static>, GlyphId) {
        let id = self.main.glyph_id(ch);
        if id.0 == 0 {
            if let Some(face) = self.spare {
                let other = face.glyph_id(ch);
                if other.0 != 0 {
                    return (face, other);
                }
            }
        }
        (self.main, id)
    }
    fn advance(&self, ch: char) -> f32 {
        self.step(&mut None, ch).3
    }
    fn kern(&self, left: char, right: char) -> f32 {
        let mut prior = None;
        self.step(&mut prior, left);
        self.step(&mut prior, right).2
    }
    // The face and glyph for `ch`, its kerning against `prior` and its advance.
    fn step(
        &self,
        prior: &mut Option<(&'static FontRef<'static>, GlyphId)>,
        ch: char,
    ) -> (&'static FontRef<'static>, GlyphId, f32, f32) {
        let (face, id) = self.pick(ch);
        let scaled = face.as_scaled(font_scale(face, self.pixels));
        let kern = match *prior {
            Some((before, last)) if std::ptr::eq(before, face) => scaled.kern(last, id),
            _ => 0.,
        };
        *prior = Some((face, id));
        (face, id, kern, scaled.h_advance(id))
    }
}

// ab_glyph scales the ascent-to-descent span. Design sizes describe the em square.
fn font_scale(face: &FontRef<'_>, pixels: f32) -> PxScale {
    let span = face.height_unscaled();
    let em = face.units_per_em().unwrap_or(span);
    PxScale::from(pixels * span / em)
}

pub struct Canvas {
    pub palette: Palette,
    image: Pixmap,
    sx: f32,
    sy: f32,
    matrix: Transform,
}
#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Center,
}

fn rgb((r, g, b): Rgb) -> Color {
    Color::from_rgba8(r, g, b, 255)
}
fn paint(color: Rgb) -> Paint<'static> {
    let mut out = Paint::default();
    out.set_color(rgb(color));
    out
}

impl Canvas {
    pub fn new(width: u32, height: u32, logical_width: i32, logical_height: i32) -> Option<Self> {
        let palette = theme::current();
        let mut canvas = Self::with_background(
            width, height, logical_width, logical_height, palette.paper,
        )?;
        canvas.palette = palette;
        Some(canvas)
    }

    pub fn with_background(
        width: u32,
        height: u32,
        logical_width: i32,
        logical_height: i32,
        background: Rgb,
    ) -> Option<Self> {
        let sx = width as f32 / logical_width as f32;
        let sy = height as f32 / logical_height as f32;
        let mut image = Pixmap::new(width, height)?;
        image.fill(rgb(background));
        Some(Self {
            palette: LIGHT,
            image,
            sx,
            sy,
            matrix: Transform::from_scale(sx, sy),
        })
    }

    pub fn finish(self) -> Pixmap {
        self.image
    }

    pub fn picture(&mut self, area: Area, artwork: &Pixmap) {
        let layer = PixmapPaint {
            quality: tiny_skia::FilterQuality::Bicubic,
            ..PixmapPaint::default()
        };
        let matrix = Transform::from_scale(
            area.2 as f32 / artwork.width() as f32,
            area.3 as f32 / artwork.height() as f32,
        )
        .post_translate(area.0 as f32, area.1 as f32)
        .post_concat(self.matrix);
        self.image
            .draw_pixmap(0, 0, artwork.as_ref(), &layer, matrix, None);
    }

    // Match the rounded tile used by the tray. Cache the masked bitmap once.
    pub fn brand_mark(bytes: &[u8]) -> Pixmap {
        let mut mark = Pixmap::decode_png(bytes).expect("bundled brand mark");
        let (w, h) = (mark.width(), mark.height());
        let mut mask = tiny_skia::Mask::new(w, h).expect("brand mask");
        let path = Self::shape(Area(0, 0, w as i32, h as i32), w as f32 * 0.19);
        mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
        mark.apply_mask(&mask);
        mark
    }

    fn shape(area: Area, radius: f32) -> tiny_skia::Path {
        let Area(x, y, w, h) = area;
        let (x, y, w, h) = (x as f32, y as f32, w as f32, h as f32);
        let r = radius.min(w / 2.).min(h / 2.);
        let k = r * 0.5522848;
        let mut path = PathBuilder::new();
        path.move_to(x + r, y);
        path.line_to(x + w - r, y);
        path.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
        path.line_to(x + w, y + h - r);
        path.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
        path.line_to(x + r, y + h);
        path.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
        path.line_to(x, y + r);
        path.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
        path.close();
        path.finish().expect("rounded rectangle")
    }

    pub fn rounded(&mut self, area: Area, radius: f32, fill: Rgb, edge: Option<Rgb>) {
        let path = Self::shape(area, radius);
        self.image
            .fill_path(&path, &paint(fill), FillRule::Winding, self.matrix, None);
        if let Some(edge) = edge {
            self.image.stroke_path(
                &path,
                &paint(edge),
                &Stroke {
                    width: 0.85,
                    ..Stroke::default()
                },
                self.matrix,
                None,
            );
        }
    }
    /// Outline only: leave the row contents and selected/hover fill intact.
    pub fn outline(&mut self, area: Area, radius: f32, width: f32, color: Rgb) {
        let path = Self::shape(area, radius);
        self.image.stroke_path(&path, &paint(color), &Stroke { width, ..Stroke::default() }, self.matrix, None);
    }

    pub fn line(&mut self, points: &[(f32, f32)], color: Rgb, width: f32) {
        let mut path = PathBuilder::new();
        let (x, y) = points[0];
        path.move_to(x, y);
        for &(x, y) in &points[1..] {
            path.line_to(x, y);
        }
        let Some(path) = path.finish() else { return };
        let stroke = Stroke {
            width,
            line_cap: tiny_skia::LineCap::Round,
            line_join: tiny_skia::LineJoin::Round,
            ..Stroke::default()
        };
        self.image
            .stroke_path(&path, &paint(color), &stroke, self.matrix, None);
    }

    pub fn shorten_path(&self, value: &str, limit: f32, font_size: f32) -> String {
        let face = Faces::new(Weight::Regular, font_size * self.sy);
        if measure(&face, value) <= limit * self.sx {
            return value.to_owned();
        }
        // Find a fitting suffix without measuring every remaining long path.
        let width = limit * self.sx;
        let left: String = value.chars().take(3).collect();
        let prefix = format!("{left}…");
        let available = width - measure(&face, &prefix);
        if available < 0. {
            return ellipsis(&face, value, width);
        }
        let mut start = value.len();
        let mut suffix_width = 0.;
        let mut next = None;
        for (index, ch) in value.char_indices().rev() {
            if index < left.len() {
                break;
            }
            suffix_width += face.advance(ch) + next.map_or(0., |right| face.kern(ch, right));
            if suffix_width + face.kern('…', ch) > available {
                break;
            }
            next = Some(ch);
            start = index;
        }
        prefix + &value[start..]
    }
    pub fn paragraph(&mut self, area: Area, words: &str, size: f32, color: Rgb) {
        let face = Faces::new(Weight::Regular, size * self.sy);
        let max = area.2 as f32 * self.sx;
        let line_height = (size * 1.52).round() as i32;
        let mut current = String::new();
        let mut y = area.1;
        for word in words.split_whitespace() {
            let joined = if current.is_empty() {
                word.to_owned()
            } else {
                format!("{current} {word}")
            };
            if !current.is_empty() && measure(&face, &joined) > max {
                if y + line_height > area.1 + area.3 {
                    return;
                }
                self.text(
                    Area(area.0, y, area.2, line_height),
                    &current,
                    size,
                    Weight::Regular,
                    color,
                    Align::Left,
                );
                y += line_height;
                current = word.to_owned();
            } else {
                current = joined;
            }
        }
        if !current.is_empty() && y + line_height <= area.1 + area.3 {
            self.text(
                Area(area.0, y, area.2, line_height),
                &current,
                size,
                Weight::Regular,
                color,
                Align::Left,
            );
        }
    }
    pub fn text(
        &mut self,
        area: Area,
        value: &str,
        size: f32,
        weight: Weight,
        color: Rgb,
        align: Align,
    ) {
        let faces = Faces::new(weight, size * self.sy);
        let face = faces.main.as_scaled(font_scale(faces.main, faces.pixels));
        let (x, y, w, h) = (
            area.0 as f32 * self.sx,
            area.1 as f32 * self.sy,
            area.2 as f32 * self.sx,
            area.3 as f32 * self.sy,
        );
        let avail = w;
        let cut = ellipsis(&faces, value, avail);
        let mut x = match align {
            Align::Left => x,
            Align::Center => x + (w - measure(&faces, &cut)) / 2.,
        };
        let baseline = (y + (h - (face.ascent() - face.descent())) / 2. + face.ascent()).round();
        let stride = self.image.width() as usize;
        let height = self.image.height() as i32;
        let data = self.image.data_mut();
        let mut prior = None;
        for ch in cut.chars() {
            let (font, id, kern, advance) = faces.step(&mut prior, ch);
            x += kern;
            let scale = font_scale(font, faces.pixels);
            if let Some(glyph) =
                font.outline_glyph(id.with_scale_and_position(scale, point(x, baseline)))
            {
                let clip = glyph.px_bounds();
                glyph.draw(|gx, gy, coverage| {
                    let py = clip.min.y as i32 + gy as i32;
                    let px = clip.min.x as i32 + gx as i32;
                    if px >= 0 && py >= 0 && px < stride as i32 && py < height {
                        let offset = (py as usize * stride + px as usize) * 4;
                        let alpha = (coverage.clamp(0., 1.) * 255.).round() as u16;
                        for (i, c) in [color.0, color.1, color.2].iter().enumerate() {
                            data[offset + i] = ((u16::from(data[offset + i]) * (255 - alpha)
                                + u16::from(*c) * alpha
                                + 127)
                                / 255) as u8;
                        }
                    }
                });
            }
            x += advance;
        }
    }
}

fn measure(faces: &Faces, text: &str) -> f32 {
    let mut prior = None;
    text.chars()
        .map(|ch| {
            let (_, _, kern, advance) = faces.step(&mut prior, ch);
            kern + advance
        })
        .sum()
}

fn ellipsis(face: &Faces, value: &str, limit: f32) -> String {
    if measure(face, value) <= limit {
        return value.to_owned();
    }
    let mut out = String::new();
    for ch in value.chars() {
        out.push(ch);
        let test = format!("{out}…");
        if measure(face, &test) > limit {
            out.pop();
            break;
        }
    }
    if measure(face, "…") <= limit {
        out.push('…');
    }
    out
}
