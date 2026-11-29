//! Draws a [`View`] in the style of the game's own menus: a condensed bold
//! title and tab bar, section headers, rows separated by hairlines, a white
//! gradient behind the selected row, pink toggles and sliders, values as
//! `Value  1 / 4  < >`, an item counter and button prompts, and a
//! description panel beside the list. Sizes are for a 1080-line picture and
//! scale with the output.

// Drawing helpers take a position, a size and a style.
#![allow(clippy::too_many_arguments)]

use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, Rect,
    SpreadMode, Stroke, Transform,
};

use crate::menu::{Kind, View};
use crate::text::{Face, Fonts};

/// Which glyphs the prompts show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Keyboard,
    Gamepad,
}

/// A drawn menu and where it goes on the picture.
pub struct Rendered {
    pub pixmap: Pixmap,
    pub x: i32,
    pub y: i32,
}

mod palette {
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

/// Lengths at 1080 lines.
mod metric {
    pub const MARGIN_X: f32 = 64.0;
    pub const MARGIN_Y: f32 = 72.0;
    /// Top of the menu when anchored top right.
    pub const TOP_RIGHT_Y: f32 = 112.0;
    pub const LIST_W: f32 = 660.0;
    pub const DESC_W: f32 = 400.0;
    pub const GAP: f32 = 28.0;
    pub const PAD: f32 = 28.0;
    pub const TITLE_PX: f32 = 46.0;
    pub const TAB_H: f32 = 30.0;
    pub const TAB_PX: f32 = 19.0;
    pub const SECTION_PX: f32 = 25.0;
    pub const ROW_H: f32 = 44.0;
    pub const ROW_PX: f32 = 20.0;
    pub const FOOT_H: f32 = 34.0;
    pub const RADIUS: f32 = 6.0;
}

struct Canvas<'a> {
    pixmap: &'a mut Pixmap,
    s: f32,
}

impl Canvas<'_> {
    fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        if let Some(rect) = Rect::from_xywh(x, y, w.max(0.0), h.max(0.0)) {
            let mut paint = Paint::default();
            paint.set_color(color);
            self.pixmap
                .fill_rect(rect, &paint, Transform::identity(), None);
        }
    }

    fn rounded(&self, x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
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

    fn fill_rounded(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: Color) {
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

    fn stroke_rounded(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, color: Color) {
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

    fn gradient_rounded(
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

    fn circle(&mut self, cx: f32, cy: f32, r: f32, color: Color) {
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
    fn chevron(&mut self, cx: f32, cy: f32, size: f32, dir: i8, color: Color) {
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

/// Words of `text` in lines no wider than `width`.
fn wrap(face: &mut Face, text: &str, px: f32, width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let candidate = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if face.width(&candidate, px, 0.0) > width && !line.is_empty() {
                lines.push(std::mem::replace(&mut line, word.to_string()));
            } else {
                line = candidate;
            }
        }
        lines.push(line);
    }
    lines
}

/// Output scale for a picture `height` lines tall.
pub fn scale_for(height: u32) -> f32 {
    (height as f32 / 1080.0).clamp(0.5, 3.0)
}

/// Draw `view` for a picture `display_width` by `display_height`, anchored
/// to its top right corner: the list against the right edge, the
/// description panel to its left. `toast` is a short status line shown under
/// the list.
pub fn render(
    view: &View,
    fonts: &mut Fonts,
    display_width: u32,
    display_height: u32,
    device: Device,
    toast: Option<&str>,
    visible_rows: usize,
) -> Option<Rendered> {
    use metric::*;
    let drawn = render_list_first(view, fonts, display_height, device, toast, visible_rows)?;
    let s = scale_for(display_height);
    let (w, h) = (drawn.pixmap.width(), drawn.pixmap.height());
    let list_w = ((LIST_W * s).ceil() as u32).min(w);
    let desc_x = ((LIST_W + GAP) * s) as u32;
    let mut out = Pixmap::new(w, h)?;
    let paint = tiny_skia::PixmapPaint::default();
    // Description first (at the left), then the list against the right edge.
    if desc_x < w
        && let Some(desc) = drawn.pixmap.clone_rect(tiny_skia::IntRect::from_xywh(
            desc_x as i32,
            0,
            w - desc_x,
            h,
        )?)
    {
        out.draw_pixmap(0, 0, desc.as_ref(), &paint, Transform::identity(), None);
    }
    let list = drawn
        .pixmap
        .clone_rect(tiny_skia::IntRect::from_xywh(0, 0, list_w, h)?)?;
    out.draw_pixmap(
        (w - list_w) as i32,
        0,
        list.as_ref(),
        &paint,
        Transform::identity(),
        None,
    );
    // Below the game's wanted stars and suspect icons in that corner.
    Some(Rendered {
        pixmap: out,
        x: display_width as i32 - w as i32 - (MARGIN_X * s) as i32,
        y: (TOP_RIGHT_Y * s) as i32,
    })
}

/// The menu with the list at the left and the description to its right.
fn render_list_first(
    view: &View,
    fonts: &mut Fonts,
    display_height: u32,
    device: Device,
    toast: Option<&str>,
    visible_rows: usize,
) -> Option<Rendered> {
    use metric::*;
    let s = scale_for(display_height);
    let list_h = PAD * 2.0
        + TITLE_PX
        + 18.0
        + TAB_H
        + 26.0
        + 34.0
        + ROW_H * visible_rows as f32
        + 16.0
        + FOOT_H;
    let desc_lines = view
        .description
        .as_ref()
        .map(|(_, body)| wrap(&mut fonts.body, body, 18.0 * s, (DESC_W - 2.0 * PAD) * s))
        .unwrap_or_default();
    let width = (LIST_W + GAP + DESC_W) * s;
    let height = list_h * s;
    let mut pixmap = Pixmap::new(width.ceil() as u32, height.ceil() as u32)?;
    let mut c = Canvas {
        pixmap: &mut pixmap,
        s,
    };

    // List panel.
    let (lw, lh) = (LIST_W * s, list_h * s);
    c.gradient_rounded(
        0.0,
        0.0,
        lw,
        lh,
        RADIUS * s,
        vec![
            GradientStop::new(0.0, palette::panel_top()),
            GradientStop::new(1.0, palette::panel_bottom()),
        ],
        true,
    );
    c.stroke_rounded(
        0.5,
        0.5,
        lw - 1.0,
        lh - 1.0,
        RADIUS * s,
        1.0,
        palette::white(0.10),
    );

    let x0 = PAD * s;
    let inner = lw - 2.0 * PAD * s;
    let mut y = PAD * s;

    // Title.
    let title_px = TITLE_PX * s;
    let cap = fonts.display.cap_height(title_px);
    fonts.display.draw(
        c.pixmap,
        &view.title.to_uppercase(),
        x0,
        y + cap,
        title_px,
        0.4 * s,
        palette::white(1.0),
    );
    y += cap + 18.0 * s;

    // Tab bar: bumper key, tabs, bumper key.
    let tab_h = TAB_H * s;
    let tab_px = TAB_PX * s;
    let (left_key, right_key) = match device {
        Device::Gamepad => ("LB", "RB"),
        Device::Keyboard => ("7", "9"),
    };
    let key_w = keycap(&mut c, &mut fonts.display, left_key, x0, y, tab_h, false);
    let right_w = fonts.display.width(right_key, 14.0 * s, 0.0) + 12.0 * s;
    let tabs_x0 = x0 + key_w + 6.0 * s;
    let tabs_x1 = x0 + inner - right_w - 6.0 * s;
    let widths: Vec<f32> = view
        .tabs
        .iter()
        .map(|t| fonts.display.width(&t.to_uppercase(), tab_px, 0.5 * s) + 22.0 * s)
        .collect();
    // First tab shown: the earliest from which the active tab still fits.
    let active = view.active_tab.unwrap_or(usize::MAX);
    let mut first = 0;
    if active < widths.len() {
        while first < active {
            let span: f32 = widths[first..=active].iter().map(|w| w + 3.0 * s).sum();
            if tabs_x0 + span <= tabs_x1 {
                break;
            }
            first += 1;
        }
    }
    let mut tx = tabs_x0;
    for (i, tab) in view.tabs.iter().enumerate().skip(first) {
        let w = widths[i];
        if tx + w > tabs_x1 {
            break;
        }
        let selected = i == active;
        if selected {
            c.fill_rect(tx, y, w, tab_h, palette::white(1.0));
        } else {
            c.fill_rect(tx, y, w, tab_h, palette::white(0.10));
            c.stroke_rounded(
                tx + 0.5,
                y + 0.5,
                w - 1.0,
                tab_h - 1.0,
                0.0,
                1.0,
                palette::white(0.22),
            );
        }
        let color = if selected {
            palette::ink()
        } else {
            palette::white(0.92)
        };
        fonts.display.draw_centred_caps(
            c.pixmap,
            &tab.to_uppercase(),
            tx + 11.0 * s,
            y + tab_h / 2.0,
            tab_px,
            0.5 * s,
            color,
        );
        tx += w + 3.0 * s;
    }
    keycap(
        &mut c,
        &mut fonts.display,
        right_key,
        x0 + inner - right_w,
        y,
        tab_h,
        false,
    );
    y += tab_h + 26.0 * s;

    // Section header.
    let section_px = SECTION_PX * s;
    fonts.display.draw(
        c.pixmap,
        &view.page_title.to_uppercase(),
        x0,
        y + fonts.display.cap_height(section_px),
        section_px,
        0.4 * s,
        palette::white(0.95),
    );
    y += 34.0 * s;

    // Rows.
    let row_h = ROW_H * s;
    let row_px = ROW_PX * s;
    let rows_top = y;
    for row in &view.rows {
        let mid = y + row_h / 2.0;
        let dim = matches!(row.kind, Kind::Unavailable);
        if row.selected {
            c.gradient_rounded(
                x0 - 8.0 * s,
                y,
                inner + 16.0 * s,
                row_h,
                2.0 * s,
                vec![
                    GradientStop::new(0.0, palette::white(1.0)),
                    GradientStop::new(0.55, palette::white(0.82)),
                    GradientStop::new(1.0, palette::white(0.38)),
                ],
                false,
            );
        }
        let text = if row.selected {
            palette::ink()
        } else if dim {
            palette::white(0.38)
        } else {
            palette::white(0.95)
        };
        if let Kind::Header = row.kind {
            let px = 21.0 * s;
            fonts.display.draw(
                c.pixmap,
                &row.label.to_uppercase(),
                x0,
                y + row_h - 11.0 * s,
                px,
                0.4 * s,
                palette::white(0.55),
            );
        } else {
            fonts.body.draw_centred_caps(
                c.pixmap,
                &row.label,
                x0 + 6.0 * s,
                mid,
                row_px,
                0.0,
                text,
            );
            let right = x0 + inner - 6.0 * s;
            value(
                &mut c,
                fonts,
                &row.kind,
                right,
                mid,
                row_px,
                row.selected,
                dim,
            );
            c.fill_rect(
                x0 - 8.0 * s,
                y + row_h - 1.0,
                inner + 16.0 * s,
                1.0,
                palette::white(if row.selected { 0.0 } else { 0.14 }),
            );
        }
        y += row_h;
    }
    // Scroll bar, when the page is longer than the list.
    if view.more_above || view.more_below {
        let track_h = row_h * visible_rows as f32;
        let bar_x = x0 + inner + 14.0 * s;
        c.fill_rect(bar_x, rows_top, 3.0 * s, track_h, palette::white(0.12));
        let (pos, total) = view.counter;
        let thumb = (track_h * visible_rows as f32 / total.max(visible_rows) as f32).max(18.0 * s);
        let t = if total > 1 {
            (pos.saturating_sub(1)) as f32 / (total - 1) as f32
        } else {
            0.0
        };
        c.fill_rect(
            bar_x,
            rows_top + (track_h - thumb) * t,
            3.0 * s,
            thumb,
            palette::white(0.7),
        );
    }

    // Toast, counter and prompts.
    let foot_mid = lh - PAD * s - FOOT_H * s / 2.0;
    if let Some(toast) = toast {
        fonts.body.draw_centred_caps(
            c.pixmap,
            toast,
            x0,
            foot_mid - 30.0 * s,
            17.0 * s,
            0.0,
            palette::pink(),
        );
    }
    let (pos, total) = view.counter;
    let px = 19.0 * s;
    let after = fonts.body.draw_centred_caps(
        c.pixmap,
        &pos.to_string(),
        x0,
        foot_mid,
        px,
        0.0,
        palette::white(0.95),
    );
    fonts.body.draw_centred_caps(
        c.pixmap,
        &format!("  /  {total}"),
        after,
        foot_mid,
        px,
        0.0,
        palette::white(0.5),
    );
    let prompts: [(&str, &str); 2] = match device {
        Device::Gamepad => [
            ("SELECT", "A"),
            (if view.nested { "BACK" } else { "CLOSE" }, "B"),
        ],
        Device::Keyboard => [
            ("SELECT", "5"),
            (if view.nested { "BACK" } else { "CLOSE" }, "0"),
        ],
    };
    let prompt_px = 18.0 * s;
    let mut px_right = x0 + inner;
    for (label, key) in prompts.iter().rev() {
        let glyph_w = match device {
            Device::Gamepad => 22.0 * s,
            Device::Keyboard => fonts.display.width(key, 14.0 * s, 0.0) + 12.0 * s,
        };
        let gx = px_right - glyph_w;
        let gy = foot_mid - 11.0 * s;
        match device {
            Device::Gamepad => {
                c.circle(gx + 11.0 * s, foot_mid, 11.0 * s, palette::white(1.0));
                let w = fonts.display.width(key, 14.0 * s, 0.0);
                fonts.display.draw_centred_caps(
                    c.pixmap,
                    key,
                    gx + 11.0 * s - w / 2.0,
                    foot_mid,
                    14.0 * s,
                    0.0,
                    palette::ink(),
                );
            }
            Device::Keyboard => {
                keycap(&mut c, &mut fonts.display, key, gx, gy, 22.0 * s, true);
            }
        }
        let lw_ = fonts.display.width(label, prompt_px, 0.5 * s);
        let lx = gx - 8.0 * s - lw_;
        fonts.display.draw_centred_caps(
            c.pixmap,
            label,
            lx,
            foot_mid,
            prompt_px,
            0.5 * s,
            palette::white(0.95),
        );
        px_right = lx - 18.0 * s;
    }

    // Description panel.
    if let Some((title, _)) = &view.description {
        let dx = (LIST_W + GAP) * s;
        let dw = DESC_W * s;
        let head_px = 23.0 * s;
        let body_px = 18.0 * s;
        let line_h = 26.0 * s;
        let dh = (PAD * 2.0 + 30.0 + 14.0) * s + line_h * desc_lines.len() as f32;
        c.gradient_rounded(
            dx,
            0.0,
            dw,
            dh,
            RADIUS * s,
            vec![
                GradientStop::new(0.0, palette::panel_top()),
                GradientStop::new(1.0, palette::panel_bottom()),
            ],
            true,
        );
        c.stroke_rounded(
            dx + 0.5,
            0.5,
            dw - 1.0,
            dh - 1.0,
            RADIUS * s,
            1.0,
            palette::white(0.10),
        );
        let mut dy = PAD * s;
        let cap = fonts.display.cap_height(head_px);
        fonts.display.draw(
            c.pixmap,
            title,
            dx + PAD * s,
            dy + cap,
            head_px,
            0.4 * s,
            palette::white(1.0),
        );
        dy += cap + 10.0 * s;
        c.fill_rect(
            dx + PAD * s,
            dy,
            dw - 2.0 * PAD * s,
            1.0 * s.max(1.0),
            palette::white(0.45),
        );
        dy += 14.0 * s;
        for line in &desc_lines {
            dy += line_h;
            fonts.body.draw(
                c.pixmap,
                line,
                dx + PAD * s,
                dy - 7.0 * s,
                body_px,
                0.0,
                palette::white(0.92),
            );
        }
    }

    Some(Rendered {
        pixmap,
        x: (MARGIN_X * s) as i32,
        y: (MARGIN_Y * s) as i32,
    })
}

/// A white key cap with `key` in it at `x, y`, `h` tall; returns its width.
fn keycap(c: &mut Canvas, face: &mut Face, key: &str, x: f32, y: f32, h: f32, filled: bool) -> f32 {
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

/// The right-hand part of a row, right-aligned at `right`.
#[allow(clippy::too_many_arguments)]
fn value(
    c: &mut Canvas,
    fonts: &mut Fonts,
    kind: &Kind,
    right: f32,
    mid: f32,
    px: f32,
    selected: bool,
    dim: bool,
) {
    let s = c.s;
    let text = if selected {
        palette::ink()
    } else if dim {
        palette::white(0.38)
    } else {
        palette::white(0.9)
    };
    let faint = if selected {
        Color::from_rgba8(38, 22, 44, 150)
    } else {
        palette::white(0.55)
    };
    match kind {
        Kind::Toggle(on) => {
            let (w, h) = (46.0 * s, 24.0 * s);
            let x = right - w;
            let fill = if *on {
                palette::pink()
            } else if selected {
                Color::from_rgba8(38, 22, 44, 70)
            } else {
                palette::white(0.28)
            };
            c.fill_rounded(x, mid - h / 2.0, w, h, h / 2.0, fill);
            let knob_x = if *on { x + w - h / 2.0 } else { x + h / 2.0 };
            c.circle(knob_x, mid, 9.0 * s, palette::white(1.0));
            let label = if *on { "On" } else { "Off" };
            let lw = fonts.body.width(label, px, 0.0);
            fonts
                .body
                .draw_centred_caps(c.pixmap, label, x - 14.0 * s - lw, mid, px, 0.0, text);
        }
        Kind::Slider {
            value,
            min,
            max,
            decimals,
            ..
        } => {
            let number = format!("{value:.*}", usize::from(*decimals));
            let nw = 44.0 * s;
            let nwid = fonts.body.width(&number, px, 0.0);
            fonts
                .body
                .draw_centred_caps(c.pixmap, &number, right - nwid, mid, px, 0.0, text);
            let (w, h) = (150.0 * s, 8.0 * s);
            let x = right - nw - 16.0 * s - w;
            let track = if selected {
                Color::from_rgba8(38, 22, 44, 60)
            } else {
                palette::white(0.28)
            };
            c.fill_rect(x, mid - h / 2.0, w, h, track);
            let t = if max > min {
                (value - min) / (max - min)
            } else {
                0.0
            };
            c.fill_rect(x, mid - h / 2.0, w * t, h, palette::pink());
            let tick = if selected {
                palette::ink()
            } else {
                palette::white(1.0)
            };
            c.fill_rect(x + w * t - 1.5 * s, mid - 8.0 * s, 3.0 * s, 16.0 * s, tick);
        }
        Kind::Choice { options, index } => {
            let mut x = right;
            c.chevron(x - 5.0 * s, mid, 12.0 * s, 1, text);
            x -= 26.0 * s;
            c.chevron(x - 5.0 * s, mid, 12.0 * s, -1, text);
            x -= 22.0 * s;
            let count = format!("{} / {}", index + 1, options.len());
            let cw = fonts.body.width(&count, px, 0.0);
            fonts
                .body
                .draw_centred_caps(c.pixmap, &count, x - cw, mid, px, 0.0, text);
            x -= cw + 14.0 * s;
            let label = options.get(*index).map(String::as_str).unwrap_or("");
            let vw = fonts.body.width(label, px, 0.0);
            fonts
                .body
                .draw_centred_caps(c.pixmap, label, x - vw, mid, px, 0.0, text);
        }
        Kind::Submenu(_) => c.chevron(right - 5.0 * s, mid, 14.0 * s, 1, text),
        Kind::Unavailable => {
            let label = "Unavailable";
            let w = fonts.body.width(label, px * 0.9, 0.0);
            fonts
                .body
                .draw_centred_caps(c.pixmap, label, right - w, mid, px * 0.9, 0.0, faint);
        }
        Kind::Action | Kind::Header => {}
    }
}

/// The readouts panel (coordinates, speed, ...) for the top right corner of
/// a picture `display_width` by `display_height`: label above value, as the
/// game's HUD pairs a small condensed caption with its figure.
pub fn render_readouts(
    lines: &[(String, String)],
    fonts: &mut Fonts,
    display_width: u32,
    display_height: u32,
) -> Option<Rendered> {
    if lines.is_empty() {
        return None;
    }
    let s = scale_for(display_height);
    let pad = 16.0 * s;
    let label_px = 14.0 * s;
    let value_px = 19.0 * s;
    let entry_h = 50.0 * s;
    let value_w = lines
        .iter()
        .map(|(_, v)| fonts.body.width(v, value_px, 0.0))
        .fold(0.0, f32::max);
    let label_w = lines
        .iter()
        .map(|(l, _)| fonts.display.width(&l.to_uppercase(), label_px, 0.8 * s))
        .fold(0.0, f32::max);
    let width = value_w.max(label_w).max(120.0 * s) + 2.0 * pad;
    let height = entry_h * lines.len() as f32 + 2.0 * pad - 6.0 * s;
    let mut pixmap = Pixmap::new(width.ceil() as u32, height.ceil() as u32)?;
    let mut c = Canvas {
        pixmap: &mut pixmap,
        s,
    };
    c.fill_rounded(
        0.0,
        0.0,
        width,
        height,
        6.0 * s,
        Color::from_rgba8(36, 24, 44, 170),
    );
    let mut y = pad;
    for (label, value) in lines {
        let cap = fonts.display.cap_height(label_px);
        fonts.display.draw(
            c.pixmap,
            &label.to_uppercase(),
            pad,
            y + cap,
            label_px,
            0.8 * s,
            palette::white(0.6),
        );
        fonts.body.draw(
            c.pixmap,
            value,
            pad,
            y + cap + 6.0 * s + fonts.body.cap_height(value_px),
            value_px,
            0.0,
            palette::white(0.95),
        );
        y += entry_h;
    }
    // Top left: the menu takes the top right, the minimap the bottom left.
    let _ = display_width;
    Some(Rendered {
        x: (40.0 * s) as i32,
        y: (40.0 * s) as i32,
        pixmap,
    })
}
