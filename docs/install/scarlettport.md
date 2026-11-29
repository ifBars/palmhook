# Install on ScarlettPort

Palmhook runs on ScarlettPort 0.5.7 with the Palmhook adapter. The mod menu runs in game on this runtime.

You need:

- a legally owned copy of GTA VI for Xbox, version 1.0.2.1, already working under ScarlettPort 0.5.7;
- Windows 10 or 11, 64-bit.

Palmhook checks the game executable by its hash. Any other game version is refused; the game then starts without mods.

## Install with palmhook-setup

> Coming with the first release. This section describes how it will work. Until then, use the manual install below.

1. Download `palmhook-setup.exe` from the [releases page](https://github.com/ifBars/palmhook/releases).
2. Run it. It finds your ScarlettPort folder and identifies the version by the SHA-256 of `scarlett.exe`.
3. It downloads the Palmhook-enabled `scarlett.exe` built for that version and places it beside the original as a separate file. The original stays untouched.
4. It creates the `mods` folder, installs the mod menu and adds a "Play with mods" shortcut.

Start the game from "Play with mods". Running the installer again updates or repairs the install. An unknown ScarlettPort version is refused with a link to request support. The design is in [the installer notes](../../installer/README.md).

## Manual install (advanced)

This builds the Palmhook-enabled runtime from source. Players will not need it once the installer is out.

1. Install Rust (rustup) and Git. Follow ScarlettPort's own build instructions for anything else it needs.
2. Build ScarlettPort with the adapter:

   ```powershell
   git clone https://github.com/ZigZagBoi1/ScarlettPort.git
   cd ScarlettPort
   git checkout e47f23f49390fcf9741cd5af88ced88880c62659   # Release 0.5.7
   git apply <palmhook>\adapters\scarlettport\palmhook-adapter.patch
   cd engine
   cargo build --release
   ```

   The adapter takes the Palmhook host from this repository at tag `v0.1.0`. To build against a local checkout instead, see [the adapter notes](../../adapters/scarlettport/README.md).
3. Point the ScarlettPort launcher at your build: Settings, Runtime, Local build, then browse to the built `scarlett.exe` (in `engine	argetelease`; keep its `D3D12` folder beside it, as ScarlettPort's own README says) and pick a cache folder. Your release build stays as it was.
4. Build the mod menu and copy it into a `mods` folder beside the built `scarlett.exe`:

   ```powershell
   cd <palmhook>
   cargo build --release -p palmhook-menu
   mkdir <scarlett.exe folder>\mods
   copy target\release\palmhook_menu.dll <scarlett.exe folder>\mods\
   ```

5. Start the game. A new build may start with an empty pipeline cache; see the [FAQ](../faq.md#the-world-is-black-or-freezes-after-switching-builds).

The runtime loads every `.dll` in `mods` in file-name order. Rename a DLL (for example to `palmhook_menu.dll.off`) to turn it off.

## Settings

Set these in the environment the runtime starts from: open PowerShell, set them, and start the launcher (or `scarlett.exe`) from the same window, so the runtime inherits them.

```powershell
$env:VI_COMPANION_MUTATION = '1'                          # let mods change the game
$env:SCARLETT_SCRIPT_HOOK_LOG = "$env:TEMP\palmhook-hook.json"
$env:VI_MOD_MENU_LOG = "$env:TEMP\palmhook-menu.jsonl"
```

| Variable | Meaning |
| --- | --- |
| `VI_COMPANION_MUTATION` | `1` lets mods change the game. Without it, mods only read. |
| `SCARLETT_MODS_DIR` | Load mods from this folder instead of `mods` beside `scarlett.exe`. |
| `SCARLETT_COMPANION` | More mod DLLs, separated by `;`, loaded after the folder's. |
| `SCARLETT_SCRIPT_HOOK` | Unset: run mods when there are any. `0`: never load mods. `observe`: load no mods and only count native calls (for diagnosis). `tick`: require at least one mod. |
| `SCARLETT_SCRIPT_HOOK_LOG` | Path of the hook receipt (JSON), rewritten every 2 seconds and at exit. |
| `SCARLETT_HIDE_PADS` | XInput slots the game must not see, such as `0` or `0,2`. |
| `VI_MOD_MENU_DIR` | The menu's folder for `teleports.json` and `body-shapes.json`. Default: `palmhook-menu` in the folder the runtime starts in. |
| `VI_MOD_MENU_LOG` | Path of the menu receipt (JSON lines). |
| `PALMHOOK_TRACE_NATIVES` | Record every native call to this JSON-lines file. See [Reporting native issues](../reporting-native-issues.md). |

Each `SCARLETT_` setting of the host (`MODS_DIR`, `COMPANION`, `SCRIPT_HOOK`, `SCRIPT_HOOK_LOG`) can also be given as `PALMHOOK_<NAME>`, which every Palmhook runtime reads first. An empty value counts as unset.

## Check that it works

**The console.** At start-up ScarlettPort prints a line like:

```text
script hook    Tick on PLAYER_PED_ID at +0x4504480 (GTA VI Xbox 1.0.2.1)
```

A mod that did not start prints `companion      not started: <reason>`. The other mods still run.

**The hook receipt** (`SCARLETT_SCRIPT_HOOK_LOG`). Check that:

- `build` is `b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93`;
- `mode` is `Tick`;
- `ticks` and `companion_calls` grow while you play.

**The menu receipt** (`VI_MOD_MENU_LOG`). The first line has `"kind":"init"`. Check that:

- `verified_wrappers` is 1191 and `failed_wrappers` is 0;
- `fonts` is `true`;
- `mutation` matches what you set;
- `host.name` is `ScarlettPort`.

**In game.** Press F4 (or RB + X on a controller) to open the menu. See [Mod menu](../mod-menu.md) for the controls.

If something is wrong, see the [FAQ](../faq.md).

## Remove

Delete the mod DLLs from `mods`, or start the original ScarlettPort build. Palmhook changes no game files and nothing outside the runtime folder.
