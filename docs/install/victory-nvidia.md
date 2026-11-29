# Install on VIctory-NVIDIA

Palmhook has an adapter for VIctory-NVIDIA v2026.11.28.03 (commit `f4608f0`). The adapter builds and passes its tests, the mod menu opened and drew over the game on that release in a bounded run, and its real-image test maps the real executable with every one of the 1,430 natives intact. On the earlier v2026.11.28.01 adapter the menu also navigated, and frame rate was unchanged with it loaded. Fewer menu items have been watched in play here than on ScarlettPort, so please report what you see.

You need:

- a working VIctory-NVIDIA installation with your own copy of the game;
- Windows 10 or 11, 64-bit.

Palmhook checks the game executable by its hash. Any other game version is refused; the game then starts without mods.

Setup also checks `victory.exe` by its hash. This Palmhook build is for VIctory-NVIDIA [v2026.11.28.03](https://github.com/trustno1-coder/VIctory-NVIDIA/releases/tag/v2026.11.28.03); keep that release's `victory.exe` for playing with mods. VIctory-NVIDIA often publishes several releases a day, and each one needs its own Palmhook build. Palmhook does not support v2026.11.29.01: its issue tracker has many reports of crashes, slowdowns and stalls with that release, and a test build of Palmhook on it stalled the PC during world load in both of two runs on an RTX 3060 Ti 8 GB.

Using a different runtime? [Open a request for your runtime](request-a-runtime.md).

## Install with palmhook-setup

1. Close VIctory-NVIDIA. Download and extract `Palmhook-victory-nvidia-Windows-x64.zip` from the [releases page](https://github.com/ifBars/palmhook/releases) when available.
2. Drop the original `victory.exe` onto the installer. Setup matches its SHA-256 and installs `victory-palmhook.exe` beside it.
3. Start with `Play with Palmhook.cmd`. The launcher also accepts the arguments you normally pass to `victory.exe`.

Running setup again updates or repairs the installation. To remove it, run `palmhook-setup.exe --uninstall "<runtime folder>"`. If setup does not recognize your executable, see [Request a runtime](request-a-runtime.md). For local release folders, see [Palmhook setup](../../installer/README.md).

## Manual install (advanced)

1. Install Rust (rustup) and Git. Follow VIctory-NVIDIA's own build instructions for anything else it needs.
2. Build VIctory-NVIDIA with the adapter:

   ```powershell
   git clone https://github.com/trustno1-coder/VIctory-NVIDIA.git
   cd VIctory-NVIDIA
   git checkout f4608f0c5d139e0da4f9a47ecfd4be833d264a39
   git apply <palmhook>\adapters\victory-nvidia\palmhook-adapter.patch
   cargo build --release
   ```

   The adapter takes the Palmhook host from this repository at tag `v0.1.0`. To build against a local checkout instead, see [the adapter notes](../../adapters/victory-nvidia/README.md).
3. Use the built `victory.exe` in a copy of your VIctory-NVIDIA folder, so your usual build stays as it was.
4. Build the mod menu and copy it into a `mods` folder beside that `victory.exe`:

   ```powershell
   cd <palmhook>
   cargo build --release -p palmhook-menu
   mkdir <VIctory-NVIDIA copy>\mods
   copy target\release\palmhook_menu.dll <VIctory-NVIDIA copy>\mods\
   ```

5. Start the game from that copy.

## Settings

Set these in the environment the runtime starts from: open PowerShell, set them, and start the runtime from the same window.

```powershell
$env:VI_COMPANION_MUTATION = '1'
$env:VICTORY_SCRIPT_HOOK_LOG = "$env:TEMP\palmhook-hook.json"
$env:VI_MOD_MENU_LOG = "$env:TEMP\palmhook-menu.jsonl"
```

| Variable | Meaning |
| --- | --- |
| `VI_COMPANION_MUTATION` | `1` lets mods change the game. Without it, mods only read. |
| `VICTORY_MODS_DIR` | Load mods from this folder instead of `mods` beside `victory.exe`. |
| `VICTORY_COMPANION` | More mod DLLs, separated by `;`, loaded after the folder's. |
| `VICTORY_SCRIPT_HOOK` | Unset: run mods when there are any. `0`: never load mods. `observe`: load no mods and only count native calls. `tick`: require at least one mod. |
| `VICTORY_SCRIPT_HOOK_LOG` | Path of the hook receipt (JSON), rewritten every 2 seconds and at exit. |
| `VI_MOD_MENU_DIR` | The menu's folder for `teleports.json` and `body-shapes.json`. Default: `palmhook-menu` in the folder the runtime starts in. |
| `VI_MOD_MENU_LOG` | Path of the menu receipt (JSON lines). |
| `PALMHOOK_TRACE_NATIVES` | Record every native call to this JSON-lines file. See [Reporting native issues](../reporting-native-issues.md). |

Each host setting can also be given as `PALMHOOK_<NAME>` (`PALMHOOK_MODS_DIR`, `PALMHOOK_SCRIPT_HOOK`, ...), which is read first. An empty value counts as unset.

Unlike ScarlettPort's, this adapter also keeps captured mouse buttons from the game, including keys that VIctory-NVIDIA's mouse-and-keyboard mode turns into pad input.

## VIctory-NVIDIA's own mods folder

Since v2026.11.29.01, VIctory-NVIDIA itself loads every DLL in `%LOCALAPPDATA%\victory\mods`. That folder is not Palmhook's `mods` folder beside `victory.exe`. Do not put `palmhook_menu.dll`, `palmhook_lua.dll` or other Palmhook mods there: VIctory-NVIDIA would load them without Palmhook's host, so they would not run. In that release, any DLL in that folder also makes VIctory-NVIDIA skip its DLSS Frame Generation support check, as if MFG Unlocker were loaded.

## Check that it works

The checks are the same as on ScarlettPort (see [Install on ScarlettPort](scarlettport.md#check-that-it-works)), with one difference: the menu receipt's `host.name` is `VIctory-NVIDIA`.

- The console prints `script hook    Tick on PLAYER_PED_ID ...` at start-up.
- The hook receipt shows the build `b99f876b…9e93`, mode `Tick`, and growing `ticks`.
- The menu receipt's `init` line shows 1430 verified wrappers and 0 failed.
- F4 or RB + X opens the menu.

When you report a result, include the receipts, your GPU, driver and Windows version, and what you saw. A working run is worth reporting too: it is how this runtime moves to "verified in game".
