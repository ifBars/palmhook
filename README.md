# Palmhook

Palmhook is an open-source modding kit for VIctory and compatible runtimes such as ScarlettPort and VIctory-NVIDIA. It includes an in-game mod menu, a Lua scripting host, a Rust SDK, and starter mods. Mods can call typed game natives, draw overlays, and handle keyboard and controller input. Palmhook is for offline single-player play.

## What works today

| Runtime | Status |
| --- | --- |
| ScarlettPort 0.5.7 with the Palmhook adapter | The mod menu runs in game. God mode, doors, sweat and wetness were watched working in play. |
| VIctory-NVIDIA with the Palmhook adapter | The mod menu opens, draws over Story and accepts navigation input. The adapter verified all 1,430 wrappers on the mapped game image. |
| Independent runtimes and other forks | Runtime maintainers can add the shared host or implement the companion ABI. [Integration guide](docs/install/other-forks.md) |

Palmhook verified 1,442 native wrappers through static analysis, emulation, and checks on the mapped game image. The SDK includes 305 hand-written layouts and 1,137 generated layouts. See the [native reference](docs/natives.md) for compatibility details and the scope of those checks.

The Windows Lua companion passed its earlier 21-check self-test in Story on both runtimes. The script read live player data, handled errors and drew its result alongside the mod menu. See the [Lua guide](docs/lua.md).

There are no screenshots here. The project publishes no game images, by policy.

## Play with mods

You need a legally owned copy of the game and a working install of a supported runtime. Palmhook does not provide either.

The Windows installer matches the runtime executable by SHA-256. It installs the matching Palmhook build beside it, adds Lua support, and writes a `Play with Palmhook.cmd` launcher. Setup lets you choose whether to include the mod menu. During local testing, run the installer from your assembled release folder. For example, in PowerShell:

```powershell
.\palmhook-setup.exe --from . --dry-run "C:\Games\ScarlettPort"
.\palmhook-setup.exe --from . "C:\Games\ScarlettPort"
```

Use your own runtime path. For manual builds and launch options, see the install guides.

- [ScarlettPort](docs/install/scarlettport.md)
- [VIctory-NVIDIA](docs/install/victory-nvidia.md)

Not using VIctory? [Open a request for your runtime](docs/install/request-a-runtime.md).

Mods change the game only when the launch sets `VI_COMPANION_MUTATION=1`. Without it they can read but not change anything.

## Write a mod

For a Lua mod, start from the [Lua template](templates/lua-mod), which sets up editor completion for every native, or the [hello example](examples/lua/hello). Install `mods/palmhook_lua.dll`, then copy the example folder to `mods/lua/hello`. The companion runs the script on game ticks. See the [Lua guide](docs/lua.md) for the package format and available calls.

For a Rust mod, build a Windows DLL. The SDK exports its entry points for you.

```rust
use palmhook::NativeContext;
use palmhook::companion::{Host, Mod, Tick};

#[derive(Default)]
struct Hello;

impl Mod for Hello {
    fn tick(&mut self, game: &mut NativeContext<'_>, host: &Host, _tick: Tick) {
        if let Ok(ped) = game.player_ped_id() {
            let health = game.get_entity_health(ped).unwrap_or(-1);
            host.log_info(&format!("health {health}"));
        }
    }
}

palmhook::export_mod!("hello", Hello::default());
```

Start with [Your first mod](docs/first-mod.md), which builds [`templates/hello-mod`](templates/hello-mod): it shows the player's position and health in an overlay panel and heals the player when you press F6.

## Documentation

| Page | What it covers |
| --- | --- |
| [Install on ScarlettPort](docs/install/scarlettport.md) | Getting mods running on ScarlettPort, and checking that they run |
| [Install on VIctory-NVIDIA](docs/install/victory-nvidia.md) | The same for VIctory-NVIDIA |
| [Add Palmhook to a runtime](docs/install/other-forks.md) | Host integration, compatibility checks and packaging for independent runtimes |
| [Your first mod](docs/first-mod.md) | Build, install and test `hello-mod` |
| [Natives](docs/natives.md) | Names, types, the three checks, the generator and the limits |
| [In-game notes](docs/in-game-notes.md) | What natives did in play, how to call them, and the natives that crash or misbehave |
| [Mod menu](docs/mod-menu.md) | The menu's features and the natives behind them |
| [Companion ABI](docs/companion-abi.md) | The C interface between a runtime and a mod DLL |
| [Lua](docs/lua.md) | The Lua host and its current limits |
| [Reference data](docs/reference-data.md) | Named hashes: weapons, loadouts, weather, characters |
| [Reporting native issues](docs/reporting-native-issues.md) | How to capture evidence when a native misbehaves |
| [FAQ](docs/faq.md) | Common problems |
| [Legal](docs/legal.md) | What the project publishes and never publishes |

## Repository

| Path | What it is |
| --- | --- |
| `crates/palmhook` | The SDK: catalog, typed natives, the ScarlettPort-profile backend, the mod helper |
| `crates/palmhook-host` | The runtime-neutral mod host that runtimes link: hook, mod loader, overlay and input state |
| `crates/palmhook-overlay-d3d12` | Draws mod pictures onto a D3D12 back buffer |
| `crates/palmhook-menu` | The mod menu (`palmhook_menu.dll`) |
| `crates/palmhook-ui` | Text and drawing in the game's style, shared by the mod menu and the Lua host |
| `crates/palmhook-lua` | Loads Lua packages and provides the terminal preview |
| `crates/palmhook-lua-mod` | Runs Lua packages in game (`palmhook_lua.dll`) |
| `templates/hello-mod` | The smallest useful mod |
| `adapters/` | Patches that add the host to each runtime, for CI and runtime maintainers |
| `installer/` | Runtime presets and installer instructions |
| `tools/` | Native verifiers, generators and the publishing check (Python) |
| `website/` | The documentation site and native explorer (Bun) |
| `examples/` | A Lua example and the story co-op companion (reference only) |

Build and test with `cargo test --workspace`. See [CONTRIBUTING.md](CONTRIBUTING.md).

## Report a problem

- A native does the wrong thing: use the **Native not working** issue form and follow [Reporting native issues](docs/reporting-native-issues.md).
- Anything else that breaks: use the **Bug report** form. Include your runtime and version, Windows version, GPU and driver, and the receipts described in the install guide.
- Support for another runtime: follow the [runtime request guide](docs/install/request-a-runtime.md).
- Questions and ideas: GitHub Discussions.
- Security problems: report them privately, see [SECURITY.md](SECURITY.md).

Do not attach game files, screenshots of the game or anything extracted from it.

## Licence

GPL-3.0-or-later for everything in this repository. See [LICENSE](LICENSE). Credits for the projects Palmhook builds on are in [NOTICE.md](NOTICE.md).

## Disclaimer

Palmhook is an unofficial fan project. It is not affiliated with, endorsed by or sponsored by Rockstar Games or Take-Two Interactive. Grand Theft Auto and Grand Theft Auto VI are trademarks of Take-Two Interactive Software.

Palmhook requires a legally owned copy of the game. It contains no game files and does not help anyone obtain them. Requests for game files, keys or dumps will be closed. Palmhook is for offline single-player use only: it has no online features and must not be used to cheat or interfere with anyone else's play.
