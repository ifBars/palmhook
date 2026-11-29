//! Render menu states to PNG for design review, without the game.
//!
//! `cargo run --example preview -- <background.png> <out dir>`: each state is
//! drawn over the background (scaled to 1920x1080), as the engine would.

use std::path::{Path, PathBuf};
use std::time::Instant;

use palmhook_menu::features::build_menu;
use palmhook_menu::menu::{Command, Menu};
use palmhook_menu::render::{self, Device};
use palmhook_menu::text::Fonts;
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

fn background(path: Option<&PathBuf>, w: u32, h: u32) -> Pixmap {
    let mut out = Pixmap::new(w, h).unwrap();
    out.fill(tiny_skia::Color::from_rgba8(40, 44, 52, 255));
    if let Some(bg) = path.and_then(|p| Pixmap::load_png(p).ok()) {
        let sx = w as f32 / bg.width() as f32;
        let sy = h as f32 / bg.height() as f32;
        let paint = PixmapPaint {
            quality: FilterQuality::Bicubic,
            ..PixmapPaint::default()
        };
        out.draw_pixmap(
            0,
            0,
            bg.as_ref(),
            &paint,
            Transform::from_scale(sx, sy),
            None,
        );
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn shot(
    name: &str,
    menu: &Menu,
    fonts: &mut Fonts,
    bg: &Pixmap,
    out: &Path,
    device: Device,
    toast: Option<&str>,
    readouts: &[(String, String)],
) {
    let mut frame = bg.clone();
    let (w, h) = (frame.width(), frame.height());
    let started = Instant::now();
    if let Some(r) = render::render(&menu.view(), fonts, w, h, device, toast, menu.visible_rows) {
        frame.draw_pixmap(
            r.x,
            r.y,
            r.pixmap.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }
    if let Some(r) = render::render_readouts(readouts, fonts, w, h) {
        frame.draw_pixmap(
            r.x,
            r.y,
            r.pixmap.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }
    let took = started.elapsed();
    let path = out.join(format!("{name}.png"));
    frame.save_png(&path).unwrap();
    println!(
        "{} ({:.1} ms to draw)",
        path.display(),
        took.as_secs_f64() * 1e3
    );
}

fn main() {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let bg_path = args.first().filter(|p| p.exists());
    let out = args
        .get(1)
        .cloned()
        .unwrap_or_else(|| PathBuf::from("preview"));
    std::fs::create_dir_all(&out).unwrap();
    let mut fonts = Fonts::load().expect("fonts");
    let (w, h) = (1920, 1080);
    let bg = background(bg_path, w, h);
    let mut menu = build_menu();
    menu.open = true;
    let none: Vec<(String, String)> = Vec::new();

    shot(
        "01-main",
        &menu,
        &mut fonts,
        &bg,
        &out,
        Device::Gamepad,
        None,
        &none,
    );
    menu.command(Command::Select); // Player
    menu.command(Command::Select); // God mode on
    shot(
        "02-player",
        &menu,
        &mut fonts,
        &bg,
        &out,
        Device::Gamepad,
        Some("God mode on"),
        &none,
    );
    for _ in 0..3 {
        menu.command(Command::Down);
    }
    menu.command(Command::Right);
    menu.command(Command::Right);
    shot(
        "03-slider",
        &menu,
        &mut fonts,
        &bg,
        &out,
        Device::Keyboard,
        None,
        &none,
    );
    for _ in 0..9 {
        menu.command(Command::Down);
    }
    shot(
        "04-scrolled-unavailable",
        &menu,
        &mut fonts,
        &bg,
        &out,
        Device::Gamepad,
        None,
        &none,
    );
    menu.command(Command::NextTab);
    menu.command(Command::NextTab);
    menu.command(Command::NextTab); // World
    for _ in 0..5 {
        menu.command(Command::Down);
    }
    menu.command(Command::Right);
    menu.command(Command::Right);
    let readouts = vec![
        ("Position".to_string(), "-1203.4  -1567.9  4.6".to_string()),
        ("Heading".to_string(), "212°".to_string()),
        ("Frame rate".to_string(), "31 FPS".to_string()),
        ("Speed".to_string(), "86 km/h   53 mph".to_string()),
    ];
    shot(
        "05-world-weather",
        &menu,
        &mut fonts,
        &bg,
        &out,
        Device::Gamepad,
        Some("Weather: Thunderstorm"),
        &readouts,
    );
}
