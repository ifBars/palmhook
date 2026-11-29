//! Text from TrueType outlines (skrifa) filled with tiny-skia.
//!
//! The menu uses fonts that ship with Windows, read at run time, so no font
//! is redistributed: Bahnschrift (a variable DIN with weight and width axes)
//! at its condensed bold instance for headings, the nearest match to the
//! game's condensed display face, and Segoe UI for body text.

// Drawing helpers take a position, a size and a style.
#![allow(clippy::too_many_arguments)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use skrifa::instance::{Location, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};

/// One face at one variation location.
pub struct Face {
    font: FontRef<'static>,
    location: Location,
    /// Unscaled advance and outline per glyph, built on first use.
    cache: HashMap<GlyphId, (f32, Option<tiny_skia::Path>)>,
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

fn fonts_dir() -> PathBuf {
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
        let dir = fonts_dir();
        let condensed = load(&dir, "bahnschrift.ttf")?;
        Ok(Fonts {
            display: Face::new(condensed, &[("wght", 700.0), ("wdth", 75.0)])?,
            body: Face::new(load(&dir, "segoeui.ttf")?, &[])?,
            strong: Face::new(load(&dir, "seguisb.ttf")?, &[])?,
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
        })
    }

    fn glyph(&mut self, ch: char) -> (f32, Option<tiny_skia::Path>) {
        let gid = self.font.charmap().map(ch).unwrap_or(GlyphId::NOTDEF);
        if let Some(cached) = self.cache.get(&gid) {
            return cached.clone();
        }
        let advance = self
            .font
            .glyph_metrics(Size::unscaled(), &self.location)
            .advance_width(gid)
            .unwrap_or(0.0);
        let path = self.font.outline_glyphs().get(gid).and_then(|outline| {
            let mut pen = Pen(PathBuilder::new());
            outline
                .draw(
                    DrawSettings::unhinted(Size::unscaled(), &self.location),
                    &mut pen,
                )
                .ok()?;
            pen.0.finish()
        });
        self.cache.insert(gid, (advance, path.clone()));
        (advance, path)
    }

    /// Width of `text` at `px` pixels per em, with `tracking` extra pixels
    /// between letters.
    pub fn width(&mut self, text: &str, px: f32, tracking: f32) -> f32 {
        let scale = px / self.units_per_em;
        let n = text.chars().count();
        text.chars().map(|c| self.glyph(c).0 * scale).sum::<f32>()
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
            let (advance, path) = self.glyph(ch);
            if let Some(path) = path {
                // Font units are y-up; the picture is y-down.
                let t = Transform::from_row(scale, 0.0, 0.0, -scale, pen_x, y);
                pixmap.fill_path(&path, &paint, FillRule::Winding, t, None);
            }
            pen_x += advance * scale + tracking;
        }
        pen_x - tracking
    }

    /// Draw `text` so that its capitals are centred on `centre_y`.
    #[allow(clippy::too_many_arguments)]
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
