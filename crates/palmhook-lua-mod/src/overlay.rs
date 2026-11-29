//! Overlay text: every `vi.draw_text` of a frame becomes one picture.

use font8x8::{BASIC_FONTS, UnicodeFonts};
use palmhook::companion::Picture;

/// Each glyph pixel is drawn this many screen pixels wide and tall.
pub(crate) const SCALE: i32 = 2;
/// Space between a line's backing box and its text.
pub(crate) const PAD: i32 = 4;
/// Height of one line's box.
pub(crate) const LINE_HEIGHT: i32 = 8 * SCALE + 2 * PAD;
/// Longest text one call draws, in characters.
pub(crate) const MAX_CHARS: usize = 200;
/// Positions are clamped to this square.
pub(crate) const MAX_POSITION: i32 = 4000;

const BACKING: [u8; 4] = [16, 20, 28, 200];

/// One line of text with its top left corner in screen pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TextItem {
    pub x: i32,
    pub y: i32,
    pub text: String,
    /// Straight red, green, blue, alpha.
    pub rgba: [u8; 4],
}

impl TextItem {
    /// Clamp the position and keep printable characters only.
    pub(crate) fn new(x: i32, y: i32, text: &str, rgba: [u8; 4]) -> Self {
        Self {
            x: x.clamp(0, MAX_POSITION),
            y: y.clamp(0, MAX_POSITION),
            text: text
                .chars()
                .filter(|c| !c.is_control())
                .take(MAX_CHARS)
                .collect(),
            rgba,
        }
    }

    fn width(&self) -> i32 {
        self.text.chars().count() as i32 * 8 * SCALE + 2 * PAD
    }
}

/// `0xRRGGBBAA` as bytes.
pub(crate) fn rgba(color: u32) -> [u8; 4] {
    color.to_be_bytes()
}

/// One picture holding every item, and where its top left corner goes.
/// `None` when there is nothing to draw.
pub(crate) fn compose(items: &[TextItem]) -> Option<(Picture, i32, i32)> {
    let left = items.iter().map(|item| item.x).min()?;
    let top = items.iter().map(|item| item.y).min()?;
    let right = items.iter().map(|item| item.x + item.width()).max()?;
    let bottom = items.iter().map(|item| item.y + LINE_HEIGHT).max()?;
    let mut picture = Picture::new((right - left) as u32, (bottom - top) as u32);
    for item in items {
        let (x, y) = (item.x - left, item.y - top);
        picture.fill_rect(x, y, item.width() as u32, LINE_HEIGHT as u32, BACKING);
        for (column, character) in item.text.chars().enumerate() {
            let glyph = BASIC_FONTS
                .get(character)
                .or_else(|| BASIC_FONTS.get('?'))
                .unwrap_or_default();
            let glyph_left = x + PAD + column as i32 * 8 * SCALE;
            for (row, bits) in glyph.iter().enumerate() {
                for bit in 0..8 {
                    if bits & (1 << bit) != 0 {
                        picture.fill_rect(
                            glyph_left + bit * SCALE,
                            y + PAD + row as i32 * SCALE,
                            SCALE as u32,
                            SCALE as u32,
                            item.rgba,
                        );
                    }
                }
            }
        }
    }
    Some((picture, left, top))
}
