# Your first mod

This tutorial builds `hello-mod`, the template in [`templates/hello-mod`](../templates/hello-mod). It:

- reads the player's position and health four times a second;
- shows them in a small panel at the top left, when the runtime draws overlays;
- heals the player when you press F6, when changes are allowed.

You need Rust (install it with rustup; the repository pins the toolchain in `rust-toolchain.toml`), Windows, and a runtime with the Palmhook adapter for the in-game part ([ScarlettPort](install/scarlettport.md) or [VIctory-NVIDIA](install/victory-nvidia.md)).

## 1. Create the crate

Create the crate beside your `palmhook` source checkout. If you keep the SDK elsewhere, adjust its dependency path in `Cargo.toml`.

```powershell
cargo new --lib hello-mod
cd hello-mod
```

`Cargo.toml`:

```toml
[package]
name = "hello-mod"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["cdylib"]          # a DLL the runtime loads

[dependencies]
palmhook = { path = "../palmhook/crates/palmhook" }
font8x8 = "0.3"                  # 8x8 glyphs for the panel text

[profile.release]
panic = "abort"                  # never unwind into the runtime
```

## 2. Write the mod

A mod is a type that implements `palmhook::companion::Mod`. `export_mod!` turns it into a DLL the runtime can load. The helper behind it:

- checks that the game executable matches the supported profile;
- checks each native's wrapper in the running game and allows only the ones that pass;
- refuses changes unless the launch sets `VI_COMPANION_MUTATION=1`;
- calls `tick` once per game frame on the game's script thread, and catches panics.

The core of `src/lib.rs`:

```rust
use palmhook::companion::{Host, Mod, Picture, Tick, abi, keys};
use palmhook::{NativeContext, NativeError};

#[derive(Default)]
struct HelloMod {
    heal_key: keys::Edge,
    last_refresh: Option<u32>,
    shown: Vec<String>,
    status: String,
}

impl Mod for HelloMod {
    fn tick(&mut self, game: &mut NativeContext<'_>, host: &Host, tick: Tick) {
        // F6: heal. Read the key every tick so a short press is not missed.
        if self.heal_key.pressed(keys::is_down(keys::F6)) {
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

        // Refresh the panel every 250 ms of game time.
        let due = self.last_refresh.is_none_or(|at| tick.game_timer.wrapping_sub(at) >= 250);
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
        lines.push(if self.status.is_empty() { "F6: heal".into() } else { self.status.clone() });

        // Draw only when the text changed: each picture is uploaded once.
        if lines != self.shown && host.has(abi::CAP_OVERLAY) {
            host.show(0, &panel(&lines), 24, 24);
            self.shown = lines;
        }
    }
}

fn read_player(game: &mut NativeContext<'_>) -> Result<(f32, f32, f32, i32, i32), NativeError> {
    let ped = game.player_ped_id()?;
    let at = game.get_entity_coords(ped)?;
    Ok((at.x, at.y, at.z, game.get_entity_health(ped)?, game.get_entity_max_health(ped)?))
}

fn heal(game: &mut NativeContext<'_>) -> Result<i32, NativeError> {
    let ped = game.player_ped_id()?;
    let max = game.get_entity_max_health(ped)?;
    game.set_entity_health(ped, max)?;
    Ok(max)
}

palmhook::export_mod!("hello-mod", HelloMod::default());
```

`panel` draws the lines onto a `Picture` with `font8x8`; see the template for it. `Picture` holds premultiplied RGBA pixels; `set` and `fill_rect` take ordinary (straight) RGBA colours.

Things to know:

- **Natives** are methods on `NativeContext`. They work only inside `tick`. See [Natives](natives.md) for the typed helpers and `invoke`.
- **Entities** are `EntityRef` tokens, not raw handles. After a load or character switch an old one fails with `StaleEntity`; fetch the ped again each tick, as above.
- **The overlay**: each mod has four layers (0 to 3). `host.show` replaces a layer's picture until the next call; `host.hide` clears it. Submit only on change. Pictures are at most 4096 pixels each way. `host.display_size()` gives the presented size for layout.
- **Input**: `keys::is_down` reads the keyboard with `GetAsyncKeyState`. If a key must not also reach the game (a menu), call `host.capture_input(&[vk], pad_buttons)` while you use it and `host.release_input()` after.
- **Keep `tick` short.** The game waits for it. Do file and network work on your own threads.

## 3. Build

```powershell
cargo build --release
```

The DLL is `target\release\hello_mod.dll`. Inside the Palmhook repository the template builds with the workspace: `cargo build --release -p hello-mod`.

The unit test checks the panel layout without the game:

```powershell
cargo test
```

## 4. Install

Copy `hello_mod.dll` into the runtime's `mods` folder, beside `scarlett.exe` or `victory.exe`. To try it next to the mod menu, keep both DLLs there. They run one after the other each frame, in file-name order, each with its own overlay layers.

## 5. Test

Start the runtime from a PowerShell window with the receipts on:

```powershell
$env:VI_COMPANION_MUTATION = '1'
$env:SCARLETT_SCRIPT_HOOK_LOG = "$env:TEMP\palmhook-hook.json"     # VICTORY_ on VIctory-NVIDIA
$env:PALMHOOK_TRACE_NATIVES = "$env:TEMP\hello-trace.jsonl"         # optional
```

Then load your save. You should see:

- in the runtime's console, the hook line (`script hook    Tick on PLAYER_PED_ID ...`) and the mod's log lines, prefixed with its name: `hello-mod: hosted by ScarlettPort ...`, then `hello-mod: 1442 wrappers verified, 0 failed; changes allowed` and `hello-mod: started: ...`;
- the panel at the top left with your position and health;
- after F6, `Healed to <max>` in the panel and in the log.

If the panel does not appear:

| What you see | Cause |
| --- | --- |
| No `hello-mod:` lines at all | The DLL is not in the `mods` folder the runtime reads, or the hook is off (`SCRIPT_HOOK=0`). |
| `unsupported game build ... declining` | The game executable hash differs from the supported profile. Check the [build identity](install/other-forks.md#how-the-game-build-is-identified). |
| `Player not readable: ... Unavailable` | That native did not verify in this process. Check the `wrappers verified` line. |
| Log lines but no panel | The runtime does not draw overlays (`capabilities` without bit 0 in the `hosted by` line). |
| `Healing needs VI_COMPANION_MUTATION=1` | Set it before starting the runtime. |

`PALMHOOK_TRACE_NATIVES` writes one JSON line per native call, with the cells sent and returned. It is the first thing to attach if a native misbehaves; see [Reporting native issues](reporting-native-issues.md).

## Without the helper

`export_mod!` covers ABI versions 2 and 3. If you need something it does not offer, the raw interface is in [Companion ABI](companion-abi.md), and `crates/palmhook-menu/src/lib.rs` shows a complete hand-written export.

## Lua

For a script you can edit without recompiling, copy the [Lua hello example](../examples/lua/hello) to `mods/lua/hello` and install the Lua companion. See [Lua](lua.md).
