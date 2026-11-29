# Palmhook

Palmhook is an open-source modding kit for the Xbox build of GTA VI (version 1.0.2.1) when it runs on a PC through a community translation layer such as ScarlettPort or VIctory-NVIDIA. It gives mods typed access to the game's natives, an overlay to draw on, and keyboard and controller input. It includes a trainer-style mod menu, a template for your own mods, and the tools that check every native against the game executable. It is for offline single-player play only.

## What works today

| Runtime | Status |
| --- | --- |
| ScarlettPort 0.5.7 with the Palmhook adapter | The mod menu runs in game. God mode, doors, sweat and wetness were watched working in play. |
| VIctory-NVIDIA with the Palmhook adapter | The mod menu runs in game: it opens, draws over the game and navigates, with all 1,191 natives verified. Frame rate was unchanged with the menu loaded. |
| Other runtimes of the VIctory lineage | Not supported yet. [Porting the adapter](docs/install/other-forks.md) is four small integration points. |

The SDK has 1,191 natives for this build: 278 written by hand and 913 generated. Each one passed a static check against the executable, an emulator run of its wrapper, and a check on the real mapped image. Those checks show that Palmhook calls each native correctly. They do not show what every native does in the game; see [Natives](docs/natives.md).

There are no screenshots here. The project publishes no game images, by policy.

## Play with mods

You need a legally owned copy of the game and a working install of a supported runtime. Palmhook does not provide either.

**The installer (coming with the first release).** Run `palmhook-setup`. It finds your runtime, downloads the Palmhook-enabled build of that exact version, places it beside the original without changing it, creates the `mods` folder, installs the mod menu and adds a "Play with mods" shortcut. Running it again updates or repairs. The design is in [installer/README.md](installer/README.md).

**Until then (advanced).** Build the Palmhook-enabled runtime yourself and copy mods into its `mods` folder. The steps are in the install guide for your runtime:

- [ScarlettPort](docs/install/scarlettport.md)
- [VIctory-NVIDIA](docs/install/victory-nvidia.md)

Mods change the game only when the launch sets `VI_COMPANION_MUTATION=1`. Without it they can read but not change anything.

## Write a mod

A mod is a Windows DLL written in Rust. The SDK exports the entry points for you:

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
| [Other runtimes](docs/install/other-forks.md) | For runtime maintainers: the four integration points |
| [Your first mod](docs/first-mod.md) | Build, install and test `hello-mod` |
| [Natives](docs/natives.md) | Names, types, the three checks, the generator and the limits |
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
| `crates/palmhook-lua` | Runs Lua mod bundles against a backend (preview only for now) |
| `templates/hello-mod` | The smallest useful mod |
| `adapters/` | Patches that add the host to each runtime, for CI and runtime maintainers |
| `installer/` | The installer design |
| `tools/` | Native verifiers, generators and the publishing check (Python) |
| `website/` | The documentation site and native explorer (Bun) |
| `examples/` | A Lua example and the story co-op companion (reference only) |

Build and test with `cargo test --workspace`. See [CONTRIBUTING.md](CONTRIBUTING.md).

## Report a problem

- A native does the wrong thing: use the **Native not working** issue form and follow [Reporting native issues](docs/reporting-native-issues.md).
- Anything else that breaks: use the **Bug report** form. Include your runtime and version, Windows version, GPU and driver, and the receipts described in the install guide.
- Support for another runtime: use the **Runtime or adapter request** form.
- Questions and ideas: GitHub Discussions.
- Security problems: report them privately, see [SECURITY.md](SECURITY.md).

Do not attach game files, screenshots of the game or anything extracted from it.

## Licence

GPL-3.0-or-later for everything in this repository. See [LICENSE](LICENSE). Credits for the projects Palmhook builds on are in [NOTICE.md](NOTICE.md).

## Disclaimer

Palmhook is an unofficial fan project. It is not affiliated with, endorsed by or sponsored by Rockstar Games or Take-Two Interactive. Grand Theft Auto and Grand Theft Auto VI are trademarks of Take-Two Interactive Software.

Palmhook requires a legally owned copy of the game. It contains no game files and does not help anyone obtain them. Requests for game files, keys or dumps will be closed. Palmhook is for offline single-player use only: it has no online features and must not be used to cheat or interfere with anyone else's play.
