# FAQ

## The menu does not show

Work through these in order. The receipts are described in the install guide for your runtime.

1. **Is the DLL in the right folder?** Mods load from `mods` beside the runtime's executable (`scarlett.exe` or `victory.exe`) that you actually start, or from `SCARLETT_MODS_DIR` / `VICTORY_MODS_DIR` / `PALMHOOK_MODS_DIR` if set. A DLL renamed to `.off` is skipped.
2. **Is the hook on?** The console should print `script hook    Tick on PLAYER_PED_ID ...`. If it does not, check that `SCARLETT_SCRIPT_HOOK` (or `VICTORY_` / `PALMHOOK_SCRIPT_HOOK`) is not `0` or `observe`, and that you are running a build with the Palmhook adapter.
3. **Does the game executable match the supported profile?** The hook receipt's `build` must be `b99f876b…9e93`. Another build stops the launch with "has no script hook sites" when mods are present, or the mod logs "unsupported build; declining".
4. **Did the menu start?** Look for `palmhook-menu:` lines in the console. "fonts not loaded" means Bahnschrift or Segoe UI is missing from the Windows fonts folder; set `VI_MOD_MENU_FONTS` to a folder with `bahnschrift.ttf`, `segoeui.ttf` and `seguisb.ttf`.
5. **Did you press the right key?** F4, F5 or F8 on the keyboard; RB + X (or RB + D-pad right) on an Xbox controller; R1 + Square on a PlayStation controller. The menu also waits for the first presented frame.

## Menu items say "Not available"

Changes to the game are off unless the launch sets `VI_COMPANION_MUTATION=1`. Set it in the window you start the runtime from. Items that exist in the menu but have no native in this build are listed as unavailable with the reason in their description.

## Some menu items do nothing visible

Every native is checked to be called correctly, but not every effect has been watched in game. Weapons given through loadouts and spawning story characters are not confirmed in play yet. Please report what you see; see [Reporting native issues](reporting-native-issues.md).

## The body shape page says "Preset values not generated"

The preset values are game data, so Palmhook does not ship them. Generate them from your own copy of the game: extract `PedBodyTypes.meta` with a tool you trust, then run

```powershell
python -I tools/gen_body_shapes.py <PedBodyTypes.meta> <menu folder>\body-shapes.json
```

The menu folder is `VI_MOD_MENU_DIR`, or `palmhook-menu` in the folder the runtime starts in. The body page still has no native that applies a shape to your character; the sliders only hold values for now.

## The world is black or freezes after switching builds

A runtime compiles GPU pipelines the first time it meets them and keeps them in its cache. A new build of the runtime, such as a Palmhook-enabled one, can start with an empty cache: the first run shows a black or partly black world and long freezes while pipelines compile. This is not caused by mods. Let it finish, or seed the cache the way your runtime documents (ScarlettPort: `scarlett pipeline-cache --seed`, and its shader prewarm). Later runs are faster.

## Textures stay black or blurry

ScarlettPort limits the GPU memory it uses for texture copies. If many textures stay black while your card has memory free, raise the limit with `SCARLETT_TEXTURE_BUDGET_MB` (for example `3072` on an 8 GB card). Too high a value can push the card's memory into system memory and slow the game or end it. This is a runtime setting, not a Palmhook one.

## The game runs slowly

The translation layers run this game at low frame rates on most PCs today; Palmhook does not change that. The mod menu is built to cost close to nothing: closed, it calls no natives, and its pictures are drawn on a worker thread only when they change. The native trace (`PALMHOOK_TRACE_NATIVES`) does slow the game, so turn it off when you are not capturing a problem.

## Controls: the game also reacts to menu keys

On a runtime that keeps captured inputs from the game (both supported adapters do), menu keys and buttons do not reach the game while the menu is open. ScarlettPort's adapter does not filter mouse buttons; VIctory-NVIDIA's does. If the game still reacts, check the `capabilities` in the menu's start-up line: bit 1 (`0x2`) means input capture is supported.

## Can I play online, or use Palmhook in multiplayer?

No. Palmhook is for offline single-player play only. It has no online features. Keep the game offline, as the runtimes already do. Mods that interfere with anyone else's play are not welcome here.

## Can I use another runtime?

Not using VIctory? [Open a request for your runtime](install/request-a-runtime.md). Runtime maintainers can follow the [integration guide](install/other-forks.md).

## Where do I get the game or the runtime?

Not here. You need a legally owned copy of the game and a supported runtime from its own project. Issues asking for game files, keys or dumps are closed.

## Is this safe?

Native mod DLLs run inside the game process with your Windows account’s permissions. Install DLLs from authors you trust. The Lua companion gives each script its own Lua state and limits its memory and execution. See the [Lua guide](lua.md) for the functions a script can use.
