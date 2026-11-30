//! Text and drawing in the style of the game's own menus, shared by the mod
//! menu (`palmhook-menu`) and the Lua host (`palmhook-lua-mod`).
//!
//! [`text`] reads TrueType fonts that ship with Windows at run time, so no
//! font is redistributed. [`paint`] holds the palette and the shapes the
//! menus are built from.

pub mod paint;
pub mod text;

pub use tiny_skia;
