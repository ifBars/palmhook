//! Text from TrueType outlines (skrifa) filled with tiny-skia.
//!
//! The menus use fonts that ship with Windows, read at run time, so no font
//! is redistributed: Bahnschrift (a variable DIN with weight and width axes)
//! at its condensed bold instance for headings, the nearest match to the
//! game's condensed display face, and Segoe UI for body text.
//!
//! [`Face::draw`] fills each glyph's outline. [`Face::fill_text`] keeps each
//! glyph's coverage per size and quarter-pixel offset and blends it, which
//! is several times faster once a glyph has been drawn.

// Drawing helpers take a position, a size and a style.
#![allow(clippy::too_many_arguments)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use skrifa::instance::{Location, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use tiny_skia::{
    Color, FillRule, Mask, Paint, PathBuilder, Pixmap, PremultipliedColorU8, Transform,
};

/// Horizontal offsets a glyph's coverage is kept at, per pixel.
const PHASES: i32 = 4;
/// Coverage masks kept per face before the cache starts over.
const MAX_MASKS: usize = 4096;

/// One glyph's advance and outline, in font units.
struct Glyph {
    id: GlyphId,
    advance: f32,
    path: Option<tiny_skia::Path>,
}

/// A glyph's coverage at one size and offset. `left` and `top` place it
/// relative to the pen position on the baseline.
struct Coverage {
    left: i32,
    top: i32,
    width: usize,
    height: usize,
    alpha: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct CoverageKey {
    glyph: GlyphId,
    quarter_px: u32,
    phase: u8,
}

/// One face at one variation location.
pub struct Face {
    font: FontRef<'static>,
    location: Location,
    /// Unscaled advance and outline per character, built on first use.
    cache: HashMap<char, Glyph>,
    coverage: HashMap<CoverageKey, Coverage>,
    units_per_em: f32,
    ascent: f32,
    cap_height: f32,
}

/// The menu's three text styles.
pub struct Fonts {
    /// Condensed bold, for titles, tabs, section headers and prompts.
    pub display: Face,
    /// Regular body text.
    pub body: Face,
    /// Semibold body text, for emphasis.
    pub strong: Face,
}

#[derive(Debug)]
pub struct FontError(pub String);

impl std::fmt::Display for FontError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// `VI_MOD_MENU_FONTS`, else the Windows font folder.
pub fn fonts_dir() -> PathBuf {
    std::env::var_os("VI_MOD_MENU_FONTS")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("WINDIR").map(|w| Path::new(&w).join("Fonts")))
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows\Fonts"))
}

fn load(dir: &Path, name: &str) -> Result<&'static [u8], FontError> {
    let path = dir.join(name);
    std::fs::read(&path)
        .map(|bytes| &*Box::leak(bytes.into_boxed_slice()))
        .map_err(|e| FontError(format!("{}: {e}", path.display())))
}

impl Fonts {
    /// Load from the Windows font folder, or `VI_MOD_MENU_FONTS`.
    pub fn load() -> Result<Fonts, FontError> {
        Self::load_from(&fonts_dir())
    }

    /// Load from `dir`. The font files stay in memory for the life of the
    /// process; load once.
    pub fn load_from(dir: &Path) -> Result<Fonts, FontError> {
        let condensed = load(dir, "bahnschrift.ttf")?;
        Ok(Fonts {
            display: Face::new(condensed, &[("wght", 700.0), ("wdth", 75.0)])?,
            body: Face::new(load(dir, "segoeui.ttf")?, &[])?,
            strong: Face::new(load(dir, "seguisb.ttf")?, &[])?,
        })
    }
}

impl Face {
    pub fn new(data: &'static [u8], axes: &[(&str, f32)]) -> Result<Face, FontError> {
        let font = FontRef::new(data).map_err(|e| FontError(format!("font: {e}")))?;
        let location = font.axes().location(axes.iter().copied());
        let metrics = font.metrics(Size::unscaled(), &location);
        Ok(Face {
            units_per_em: f32::from(metrics.units_per_em.max(1)),
            ascent: metrics.ascent,
            cap_height: metrics.cap_height.unwrap_or(metrics.ascent * 0.7),
            font,
            location,
            cache: HashMap::new(),
            coverage: HashMap::new(),
        })
    }

    fn glyph(&mut self, ch: char) -> &Glyph {
        let (font, location) = (&self.font, &self.location);
        self.cache.entry(ch).or_insert_with(|| {
            let id = font.charmap().map(ch).unwrap_or(GlyphId::NOTDEF);
            let advance = font
                .glyph_metrics(Size::unscaled(), location)
                .advance_width(id)
                .unwrap_or(0.0);
            let path = font.outline_glyphs().get(id).and_then(|outline| {
                let mut pen = Pen(PathBuilder::new());
                outline
                    .draw(DrawSettings::unhinted(Size::unscaled(), location), &mut pen)
                    .ok()?;
                pen.0.finish()
            });
            Glyph { id, advance, path }
        })
    }

    /// Whether the font has a glyph for `ch`.
    pub fn has(&mut self, ch: char) -> bool {
        self.glyph(ch).id != GlyphId::NOTDEF
    }

    /// Width of `text` at `px` pixels per em, with `tracking` extra pixels
    /// between letters.
    pub fn width(&mut self, text: &str, px: f32, tracking: f32) -> f32 {
        let scale = px / self.units_per_em;
        let n = text.chars().count();
        text.chars()
            .map(|c| self.glyph(c).advance * scale)
            .sum::<f32>()
            + tracking * n.saturating_sub(1) as f32
    }

    /// Height of capitals at `px`.
    pub fn cap_height(&self, px: f32) -> f32 {
        self.cap_height * px / self.units_per_em
    }

    /// Ascent at `px`.
    pub fn ascent(&self, px: f32) -> f32 {
        self.ascent * px / self.units_per_em
    }

    /// Draw `text` with its baseline at `y`, starting at `x`. Returns the
    /// pen position after the last glyph.
    pub fn draw(
        &mut self,
        pixmap: &mut Pixmap,
        text: &str,
        x: f32,
        y: f32,
        px: f32,
        tracking: f32,
        color: Color,
    ) -> f32 {
        let scale = px / self.units_per_em;
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        let mut pen_x = x;
        for ch in text.chars() {
            let glyph = self.glyph(ch);
            if let Some(path) = &glyph.path {
                // Font units are y-up; the picture is y-down.
                let t = Transform::from_row(scale, 0.0, 0.0, -scale, pen_x, y);
                pixmap.fill_path(path, &paint, FillRule::Winding, t, None);
            }
            pen_x += glyph.advance * scale + tracking;
        }
        pen_x - tracking
    }

    /// Draw `text` so that its capitals are centred on `centre_y`.
    pub fn draw_centred_caps(
        &mut self,
        pixmap: &mut Pixmap,
        text: &str,
        x: f32,
        centre_y: f32,
        px: f32,
        tracking: f32,
        color: Color,
    ) -> f32 {
        let baseline = centre_y + self.cap_height(px) / 2.0;
        self.draw(pixmap, text, x, baseline, px, tracking, color)
    }

    /// Like [`Face::draw`], from kept coverage: each glyph is filled once
    /// per size (rounded to a quarter pixel) and horizontal quarter-pixel
    /// offset, then blended. The baseline is rounded to a whole pixel.
    pub fn fill_text(
        &mut self,
        pixmap: &mut Pixmap,
        text: &str,
        x: f32,
        y: f32,
        px: f32,
        tracking: f32,
        color: Color,
    ) -> f32 {
        let quarter_px = (px * 4.0).round().max(1.0) as u32;
        let scale = quarter_px as f32 / 4.0 / self.units_per_em;
        let baseline = y.round() as i32;
        let color = color.premultiply().to_color_u8();
        let mut pen_x = x;
        for ch in text.chars() {
            let (id, advance) = {
                let glyph = self.glyph(ch);
                (glyph.id, glyph.advance)
            };
            let whole = pen_x.floor();
            let mut phase = ((pen_x - whole) * PHASES as f32).round() as i32;
            let mut gx = whole as i32;
            if phase >= PHASES {
                phase = 0;
                gx += 1;
            }
            let key = CoverageKey {
                glyph: id,
                quarter_px,
                phase: phase as u8,
            };
            if !self.coverage.contains_key(&key) {
                if self.coverage.len() >= MAX_MASKS {
                    self.coverage.clear();
                }
                let path = self.cache[&ch].path.as_ref();
                let coverage = rasterize(path, scale, phase as f32 / PHASES as f32);
                self.coverage.insert(key, coverage);
            }
            let coverage = &self.coverage[&key];
            blend_coverage(
                pixmap,
                coverage,
                gx + coverage.left,
                baseline + coverage.top,
                color,
            );
            pen_x += advance * scale + tracking;
        }
        pen_x - tracking
    }

    /// [`Face::fill_text`] with the capitals centred on `centre_y`.
    pub fn fill_centred_caps(
        &mut self,
        pixmap: &mut Pixmap,
        text: &str,
        x: f32,
        centre_y: f32,
        px: f32,
        tracking: f32,
        color: Color,
    ) -> f32 {
        let baseline = centre_y + self.cap_height(px) / 2.0;
        self.fill_text(pixmap, text, x, baseline, px, tracking, color)
    }
}

/// Fill a glyph outline at `scale`, moved right by `dx` pixels.
fn rasterize(path: Option<&tiny_skia::Path>, scale: f32, dx: f32) -> Coverage {
    let empty = Coverage {
        left: 0,
        top: 0,
        width: 0,
        height: 0,
        alpha: Vec::new(),
    };
    let Some(path) = path else {
        return empty;
    };
    let bounds = path.bounds();
    // Font units are y-up; the picture is y-down. One pixel of margin keeps
    // anti-aliased edges inside.
    let left = (bounds.left() * scale + dx).floor() as i32 - 1;
    let right = (bounds.right() * scale + dx).ceil() as i32 + 1;
    let top = (-bounds.bottom() * scale).floor() as i32 - 1;
    let bottom = (-bounds.top() * scale).ceil() as i32 + 1;
    let (width, height) = ((right - left).max(1) as u32, (bottom - top).max(1) as u32);
    let Some(mut mask) = Mask::new(width, height) else {
        return empty;
    };
    let transform = Transform::from_row(scale, 0.0, 0.0, -scale, dx - left as f32, -top as f32);
    mask.fill_path(path, FillRule::Winding, true, transform);
    Coverage {
        left,
        top,
        width: width as usize,
        height: height as usize,
        alpha: mask.data().to_vec(),
    }
}

/// `a * b / 255`, rounded.
fn mul(a: u8, b: u8) -> u8 {
    ((u32::from(a) * u32::from(b) + 127) / 255) as u8
}

/// Blend `color` through `coverage` onto the pixmap at `x, y`.
fn blend_coverage(
    pixmap: &mut Pixmap,
    coverage: &Coverage,
    x: i32,
    y: i32,
    color: PremultipliedColorU8,
) {
    let (pw, ph) = (pixmap.width() as i32, pixmap.height() as i32);
    let x0 = x.max(0);
    let x1 = (x + coverage.width as i32).min(pw);
    let y0 = y.max(0);
    let y1 = (y + coverage.height as i32).min(ph);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let source = [color.red(), color.green(), color.blue(), color.alpha()];
    let data = pixmap.data_mut();
    for py in y0..y1 {
        let row = (py - y) as usize * coverage.width;
        for px in x0..x1 {
            let cover = coverage.alpha[row + (px - x) as usize];
            if cover == 0 {
                continue;
            }
            let at = (py as usize * pw as usize + px as usize) * 4;
            let alpha = mul(source[3], cover);
            let keep = 255 - alpha;
            for k in 0..4 {
                let src = mul(source[k], cover);
                data[at + k] = src.saturating_add(mul(data[at + k], keep));
            }
        }
    }
}

struct Pen(PathBuilder);

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.0.quad_to(cx0, cy0, x, y);
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.cubic_to(cx0, cy0, cx1, cy1, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_coverage_matches_filled_outlines() {
        // Skips where the Windows fonts are missing (CI without them).
        let Ok(mut fonts) = Fonts::load() else {
            return;
        };
        let (w, h) = (220, 40);
        let mut filled = Pixmap::new(w, h).unwrap();
        let mut kept = Pixmap::new(w, h).unwrap();
        let white = Color::WHITE;
        let a = fonts
            .body
            .draw(&mut filled, "Cuff suspect 42", 4.0, 28.0, 22.0, 0.0, white);
        let b = fonts
            .body
            .fill_text(&mut kept, "Cuff suspect 42", 4.0, 28.0, 22.0, 0.0, white);
        assert!((a - b).abs() < 0.01);
        // Same ink within anti-aliasing differences.
        let ink = |p: &Pixmap| p.data().chunks(4).map(|px| u64::from(px[3])).sum::<u64>();
        let (ia, ib) = (ink(&filled), ink(&kept));
        assert!(
            ia > 0 && (ia as f64 - ib as f64).abs() / (ia as f64) < 0.03,
            "{ia} {ib}"
        );
        // A second draw reuses the kept coverage and gives the same pixels.
        let mut again = Pixmap::new(w, h).unwrap();
        fonts
            .body
            .fill_text(&mut again, "Cuff suspect 42", 4.0, 28.0, 22.0, 0.0, white);
        assert_eq!(again.data(), kept.data());
    }
}
