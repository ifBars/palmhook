//! hello-mod: reads the player's position and health a few times a second,
//! shows them in a small overlay panel when the runtime draws overlays, and
//! heals the player when you press F6.
//!
//! Build it with `cargo build --release`, copy `hello_mod.dll` into the
//! runtime's `mods` folder, and start the game. Healing changes the game, so
//! it needs `VI_COMPANION_MUTATION=1`.

use font8x8::{BASIC_FONTS, UnicodeFonts};
use palmhook::companion::{Host, Mod, Picture, Tick, abi, keys};
use palmhook::{NativeContext, NativeError};

/// How often the panel is refreshed, in game milliseconds.
const REFRESH_MS: u32 = 250;
/// The overlay layer this mod draws on (each mod has four: 0 to 3).
const LAYER: u32 = 0;

#[derive(Default)]
struct HelloMod {
    heal_key: keys::Edge,
    last_refresh: Option<u32>,
    shown: Vec<String>,
    status: String,
    started: bool,
}

impl Mod for HelloMod {
    fn tick(&mut self, game: &mut NativeContext<'_>, host: &Host, tick: Tick) {
        if !self.started {
            self.started = true;
            host.log_info(&format!(
                "started: {} natives verified, changes {}",
                host.verified_natives(),
                if host.mutation_allowed() {
                    "allowed"
                } else {
                    "refused"
                }
            ));
        }

        // F6: heal. Read the key every tick so a short press is not missed.
        if self.heal_key.pressed(keys::is_down(keys::F6)) {
            // Changing the game needs mutation; without it the call would
            // fail with `Unavailable`.
            self.status = if !host.mutation_allowed() {
                "Healing needs VI_COMPANION_MUTATION=1".into()
            } else {
                match heal(game) {
                    Ok(health) => format!("Healed to {health}"),
                    Err(error) => format!("Heal failed: {error}"),
                }
            };
            host.log_info(&self.status);
        }

        let due = self
            .last_refresh
            .is_none_or(|at| tick.game_timer.wrapping_sub(at) >= REFRESH_MS);
        if !due {
            return;
        }
        self.last_refresh = Some(tick.game_timer);

        let mut lines = match read_player(game) {
            Ok((x, y, z, health, max)) => vec![
                format!("X {x:.1}  Y {y:.1}  Z {z:.1}"),
                format!("Health {health} / {max}"),
            ],
            Err(error) => vec![format!("Player not readable: {error}")],
        };
        lines.push(if self.status.is_empty() {
            "F6: heal".to_string()
        } else {
            self.status.clone()
        });

        // Draw only when the text changed: each submit is uploaded once.
        if lines != self.shown && host.has(abi::CAP_OVERLAY) {
            let picture = panel(&lines);
            host.show(LAYER, &picture, 24, 24);
            self.shown = lines;
        }
    }

    fn shutdown(&mut self, host: &Host) {
        host.log_info("stopped");
    }
}

/// Position (x, y, z), health and maximum health of the player's ped.
fn read_player(game: &mut NativeContext<'_>) -> Result<(f32, f32, f32, i32, i32), NativeError> {
    let ped = game.player_ped_id()?;
    let at = game.get_entity_coords(ped)?;
    let health = game.get_entity_health(ped)?;
    let max = game.get_entity_max_health(ped)?;
    Ok((at.x, at.y, at.z, health, max))
}

/// Fill the player's health to its maximum. Returns the new health.
fn heal(game: &mut NativeContext<'_>) -> Result<i32, NativeError> {
    let ped = game.player_ped_id()?;
    let max = game.get_entity_max_health(ped)?;
    game.set_entity_health(ped, max)?;
    Ok(max)
}

/// A dark panel with white 8x8 text at twice its size.
fn panel(lines: &[String]) -> Picture {
    const SCALE: i32 = 2;
    const PAD: i32 = 10;
    let longest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as i32;
    let width = (longest * 8 * SCALE + 2 * PAD) as u32;
    let height = (lines.len() as i32 * 10 * SCALE + 2 * PAD) as u32;
    let mut picture = Picture::new(width, height);
    picture.fill_rect(0, 0, width, height, [16, 20, 28, 200]);
    for (row, line) in lines.iter().enumerate() {
        let top = PAD + row as i32 * 10 * SCALE;
        for (col, ch) in line.chars().enumerate() {
            let Some(glyph) = BASIC_FONTS.get(ch) else {
                continue;
            };
            let left = PAD + col as i32 * 8 * SCALE;
            for (gy, bits) in glyph.iter().enumerate() {
                for gx in 0..8 {
                    if bits & (1 << gx) != 0 {
                        picture.fill_rect(
                            left + gx * SCALE,
                            top + gy as i32 * SCALE,
                            SCALE as u32,
                            SCALE as u32,
                            [255, 255, 255, 255],
                        );
                    }
                }
            }
        }
    }
    picture
}

palmhook::export_mod!("hello-mod", HelloMod::default());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_fits_its_text() {
        let picture = panel(&["Health 200 / 200".into(), "F6: heal".into()]);
        assert_eq!(picture.width(), 16 * 16 + 20);
        assert_eq!(picture.height(), 2 * 20 + 20);
        // Some pixels are text-white.
        assert!(
            picture
                .pixels()
                .chunks(4)
                .any(|p| p == [255, 255, 255, 255])
        );
    }
}
