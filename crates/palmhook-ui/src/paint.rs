//! The palette and shapes of the game-style menus: rounded panels with a
//! plum gradient, hairlines, a white gradient behind the selected row and
//! white key caps. Lengths are in picture pixels; `Canvas::s` is the scale
//! from a 1080-line picture.

// Drawing helpers take a position, a size and a style.
#![allow(clippy::too_many_arguments)]

use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, Rect,
    SpreadMode, Stroke, Transform,
};

use crate::text::Face;

pub mod palette {
    use tiny_skia::Color;

    pub fn white(a: f32) -> Color {
        Color::from_rgba(1.0, 1.0, 1.0, a).unwrap()
    }
    /// Text on the selected row.
    pub fn ink() -> Color {
        Color::from_rgba8(38, 22, 44, 255)
    }
    /// Toggle and slider fill.
    pub fn pink() -> Color {
        Color::from_rgba8(240, 112, 172, 255)
    }
    pub fn panel_top() -> Color {
        Color::from_rgba8(58, 28, 66, 236)
    }
    pub fn panel_bottom() -> Color {
        Color::from_rgba8(104, 50, 100, 230)
    }
}

/// A picture to draw on, and the scale from a 1080-line picture.
pub struct Canvas<'a> {
    pub pixmap: &'a mut Pixmap,
    pub s: f32,
}

impl Canvas<'_> {
    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        if let Some(rect) = Rect::from_xywh(x, y, w.max(0.0), h.max(0.0)) {
            let mut paint = Paint::default();
            paint.set_color(color);
            self.pixmap
                .fill_rect(rect, &paint, Transform::identity(), None);
        }
    }

    pub fn rounded(&self, x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
        let r = r.min(w / 2.0).min(h / 2.0);
        let mut pb = PathBuilder::new();
        pb.move_to(x + r, y);
        pb.line_to(x + w - r, y);
        pb.quad_to(x + w, y, x + w, y + r);
        pb.line_to(x + w, y + h - r);
        pb.quad_to(x + w, y + h, x + w - r, y + h);
        pb.line_to(x + r, y + h);
        pb.quad_to(x, y + h, x, y + h - r);
        pb.line_to(x, y + r);
        pb.quad_to(x, y, x + r, y);
        pb.close();
        pb.finish()
    }

    pub fn fill_rounded(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: Color) {
        if let Some(path) = self.rounded(x, y, w, h, r) {
            let mut paint = Paint::default();
            paint.set_color(color);
            paint.anti_alias = true;
            self.pixmap.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    pub fn stroke_rounded(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        width: f32,
        color: Color,
    ) {
        if let Some(path) = self.rounded(x, y, w, h, r) {
            let mut paint = Paint::default();
            paint.set_color(color);
            paint.anti_alias = true;
            let stroke = Stroke {
                width,
                ..Stroke::default()
            };
            self.pixmap
                .stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
    }

    pub fn gradient_rounded(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        stops: Vec<GradientStop>,
        vertical: bool,
    ) {
        let (start, end) = if vertical {
            (Point::from_xy(x, y), Point::from_xy(x, y + h))
        } else {
            (Point::from_xy(x, y), Point::from_xy(x + w, y))
        };
        let Some(shader) =
            LinearGradient::new(start, end, stops, SpreadMode::Pad, Transform::identity())
        else {
            return;
        };
        if let Some(path) = self.rounded(x, y, w, h, r) {
            let paint = Paint {
                shader,
                anti_alias: true,
                ..Paint::default()
            };
            self.pixmap.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, color: Color) {
        if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
            let mut paint = Paint::default();
            paint.set_color(color);
            paint.anti_alias = true;
            self.pixmap.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    /// A chevron pointing left (`dir` -1), right (1), up (-2) or down (2).
    pub fn chevron(&mut self, cx: f32, cy: f32, size: f32, dir: i8, color: Color) {
        let h = size / 2.0;
        let q = size / 4.0;
        let mut pb = PathBuilder::new();
        match dir {
            -1 => {
                pb.move_to(cx + q, cy - h);
                pb.line_to(cx - q, cy);
                pb.line_to(cx + q, cy + h);
            }
            1 => {
                pb.move_to(cx - q, cy - h);
                pb.line_to(cx + q, cy);
                pb.line_to(cx - q, cy + h);
            }
            -2 => {
                pb.move_to(cx - h, cy + q);
                pb.line_to(cx, cy - q);
                pb.line_to(cx + h, cy + q);
            }
            _ => {
                pb.move_to(cx - h, cy - q);
                pb.line_to(cx, cy + q);
                pb.line_to(cx + h, cy - q);
            }
        }
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color(color);
            paint.anti_alias = true;
            let stroke = Stroke {
                width: 1.8 * self.s,
                ..Stroke::default()
            };
            self.pixmap
                .stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
    }
}

/// A white key cap with `key` in it at `x, y`, `h` tall; returns its width.
pub fn keycap(
    c: &mut Canvas,
    face: &mut Face,
    key: &str,
    x: f32,
    y: f32,
    h: f32,
    filled: bool,
) -> f32 {
    let s = c.s;
    let px = 14.0 * s;
    let w = face.width(key, px, 0.0) + 12.0 * s;
    let kh = h.min(22.0 * s);
    let ky = y + (h - kh) / 2.0;
    c.fill_rounded(x, ky, w, kh, 4.0 * s, palette::white(1.0));
    let _ = filled;
    face.draw_centred_caps(
        c.pixmap,
        key,
        x + 6.0 * s,
        ky + kh / 2.0,
        px,
        0.0,
        palette::ink(),
    );
    w
}

/// Fill a rectangle with rounded corners of radius `r` with a gradient
/// through `stops` (offset 0 to 1, straight colour), top to bottom when
/// `vertical`, else left to right; one stop fills it plainly.
///
/// The same shape as [`Canvas::gradient_rounded`], filled row by row with
/// coverage from the exact edges (corners sampled four times per row), which
/// is several times faster than a path fill for large panels.
pub fn fill_round_rect(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    stops: &[(f32, Color)],
    vertical: bool,
) {
    if stops.is_empty() || !(w > 0.0 && h > 0.0) {
        return;
    }
    let r = r.clamp(0.0, w.min(h) / 2.0);
    let (pw, ph) = (pixmap.width() as i32, pixmap.height() as i32);
    let (x0, x1) = ((x.floor() as i32).max(0), ((x + w).ceil() as i32).min(pw));
    let (y0, y1) = ((y.floor() as i32).max(0), ((y + h).ceil() as i32).min(ph));
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    // Premultiplied colour at `t` along the gradient.
    let at = |t: f32| -> [u32; 4] {
        let t = t.clamp(0.0, 1.0);
        let next = stops
            .iter()
            .position(|(o, _)| *o >= t)
            .unwrap_or(stops.len());
        let c = if next == 0 {
            stops[0].1
        } else if next == stops.len() {
            stops[stops.len() - 1].1
        } else {
            let (o0, c0) = stops[next - 1];
            let (o1, c1) = stops[next];
            let f = if o1 > o0 { (t - o0) / (o1 - o0) } else { 1.0 };
            let mix = |a: f32, b: f32| a + (b - a) * f;
            Color::from_rgba(
                mix(c0.red(), c1.red()),
                mix(c0.green(), c1.green()),
                mix(c0.blue(), c1.blue()),
                mix(c0.alpha(), c1.alpha()),
            )
            .unwrap_or(c1)
        };
        let p = c.premultiply().to_color_u8();
        [
            u32::from(p.red()),
            u32::from(p.green()),
            u32::from(p.blue()),
            u32::from(p.alpha()),
        ]
    };
    let columns: Vec<[u32; 4]> = if vertical || stops.len() == 1 {
        Vec::new()
    } else {
        (x0..x1).map(|px| at((px as f32 + 0.5 - x) / w)).collect()
    };
    // The span [left, right) of the shape at height `sy`.
    let span = |sy: f32| -> (f32, f32) {
        let d = if sy < y + r {
            y + r - sy
        } else if sy > y + h - r {
            sy - (y + h - r)
        } else {
            0.0
        };
        let inset = if d > 0.0 {
            r - (r * r - d.min(r) * d.min(r)).sqrt()
        } else {
            0.0
        };
        (x + inset, x + w - inset)
    };
    let overlap = |px: i32, (left, right): (f32, f32)| -> f32 {
        ((px as f32 + 1.0).min(right) - (px as f32).max(left)).clamp(0.0, 1.0)
    };
    let width = pw as usize;
    let data = pixmap.data_mut();
    for py in y0..y1 {
        let (top, bottom) = (py as f32, py as f32 + 1.0);
        let vertical_cover = (bottom.min(y + h) - top.max(y)).clamp(0.0, 1.0);
        let row_colour = if vertical || stops.len() == 1 {
            at(((top + 0.5).clamp(y, y + h) - y) / h)
        } else {
            [0; 4]
        };
        let in_corner = r > 0.0 && (top < y + r || bottom > y + h - r);
        let mid = span((top + 0.5).clamp(y, y + h));
        let samples: [f32; 4] = [0.125, 0.375, 0.625, 0.875];
        let spans: [(f32, f32); 4] = if in_corner {
            samples.map(|f| span((top + f).clamp(y, y + h)))
        } else {
            [mid; 4]
        };
        // Whole pixels every sample covers: the bulk of the row.
        let (inner_l, inner_r) = if vertical_cover >= 1.0 {
            let l = spans.iter().map(|s| s.0).fold(f32::MIN, f32::max).ceil() as i32;
            let r = spans.iter().map(|s| s.1).fold(f32::MAX, f32::min).floor() as i32;
            (l.max(x0), r.min(x1))
        } else {
            (x0, x0)
        };
        let row = &mut data[py as usize * width * 4..(py as usize + 1) * width * 4];
        if inner_l < inner_r {
            let pixels = &mut row[inner_l as usize * 4..inner_r as usize * 4];
            if columns.is_empty() {
                fill_span(pixels, row_colour);
            } else {
                let colours = &columns[(inner_l - x0) as usize..(inner_r - x0) as usize];
                for (pixel, colour) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(colours) {
                    blend(pixel, *colour, 255);
                }
            }
        }
        for px in (x0..inner_l.max(x0)).chain(inner_r.max(inner_l)..x1) {
            let cover = if in_corner {
                spans.iter().map(|s| overlap(px, *s)).sum::<f32>() / 4.0
            } else {
                overlap(px, mid)
            } * vertical_cover;
            if cover <= 0.0 {
                continue;
            }
            let colour = if columns.is_empty() {
                row_colour
            } else {
                columns[(px - x0) as usize]
            };
            let i = px as usize * 4;
            blend(&mut row[i..i + 4], colour, (cover * 255.0 + 0.5) as u32);
        }
    }
}

/// Source-over one premultiplied `colour` at `cover` (0 to 255) on a pixel.
#[inline]
fn blend(pixel: &mut [u8], colour: [u32; 4], cover: u32) {
    let alpha = (colour[3] * cover + 127) / 255;
    if alpha == 0 {
        return;
    }
    if cover == 255 && (alpha == 255 || pixel[3] == 0) {
        for k in 0..4 {
            pixel[k] = colour[k] as u8;
        }
        return;
    }
    let keep = 255 - alpha;
    for k in 0..4 {
        let src = (colour[k] * cover + 127) / 255;
        pixel[k] = (src + (u32::from(pixel[k]) * keep + 127) / 255).min(255) as u8;
    }
}

/// Source-over one premultiplied colour on a run of whole pixels.
fn fill_span(pixels: &mut [u8], colour: [u32; 4]) {
    let bytes = colour.map(|c| c as u8);
    if colour[3] == 255 {
        for pixel in pixels.as_chunks_mut::<4>().0 {
            *pixel = bytes;
        }
        return;
    }
    if colour[3] == 0 {
        return;
    }
    let keep = 255 - colour[3];
    for pixel in pixels.as_chunks_mut::<4>().0 {
        if pixel[3] == 0 {
            *pixel = bytes;
        } else {
            for k in 0..4 {
                pixel[k] = (colour[k] + (u32::from(pixel[k]) * keep + 127) / 255).min(255) as u8;
            }
        }
    }
}
