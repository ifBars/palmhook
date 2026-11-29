# Lua

Palmhook runs Lua 5.4 mods through the `palmhook_lua.dll` companion. The companion loads from the runtime's `mods` folder and runs each mod in a separate Lua state on the game's script thread. Native and overlay availability depend on the runtime adapter.

The [self-test](../examples/lua/selftest) passed 21 checks in Story on ScarlettPort 0.5.7 and VIctory-NVIDIA v2026.11.28.01. Both used the Windows release DLL on an RTX 3060 Ti. The script read player coordinates, health, model and the game timer, caught an ordinary Lua error and drew its result on screen. Both runs had changes disabled, and the host refused the health write. Of the 1,191 verified wrappers, 488 were callable in that mode.

## Install a Lua mod

1. Install the bundled Lua companion with Palmhook setup. For a source build, run `cargo build --locked --release -p palmhook-lua-mod`.
2. If you built the companion yourself, copy `target\release\palmhook_lua.dll` into the runtime's companion `mods` folder.
3. Copy a folder such as [hello](../examples/lua/hello/) into `mods\lua\`, beside any Lua package ZIPs.

The companion checks for changes about once a second. Set `PALMHOOK_LUA_DIR` before starting the runtime to use a different Lua mod folder. Set `PALMHOOK_LUA_LOG` to a writable file path for a JSON Lines receipt containing loads, script logs, errors and counts. The receipt appends to an existing file.

## The entry file

The entry file can return a function. The host calls it once per script tick and passes the `vi` table. Keep state in locals captured by the function. They persist across ticks. The in-game companion also accepts a file that registers timers through the global `vi` table without returning a tick function.

```lua
local ticks = 0

return function(vi)
  ticks = ticks + 1
  if ticks % 30 == 0 and vi.get_game_timer then
    vi.log("Game timer: " .. vi.get_game_timer())
  end
end
```

## Natives on `vi`

A native function is present only when the active backend supports it on this build. In game, call it by catalog name through `vi.natives.GET_ENTITY_COORDS(ped)`, by lowercase name through `vi.get_entity_coords(ped)`, or through `vi.invoke(name_or_hash, ...)`. Use `vi.signature(name)` for the Lua signature. Call natives from a tick or timer callback.

`vi.player_ped()` returns the player's entity handle or `nil`. Pass that handle directly to natives that accept an entity. Use `vi.mutation` to check whether the runtime started with `VI_COMPANION_MUTATION=1`. Calls to state-changing natives fail without that setting.

The terminal preview exposes the subset below using demo data. There, `vi.entity` and `vi.character` are the handles provided by the preview backend.

| Call | Returns |
| --- | --- |
| `vi.does_entity_exist(entity)` | Boolean |
| `vi.get_entity_model(entity)` | Model hash |
| `vi.get_entity_coords(entity)` | `x, y, z` |
| `vi.get_entity_heading(entity)` | Heading in degrees |
| `vi.get_game_timer()` | Raw 32-bit timer that can wrap |
| `vi.get_perschar_outfit(character)` | Outfit ID |
| `vi.get_screen_coord_from_world_coord(x, y, z)` | `x, y` on success, or `nil, nil` |
| `vi.log(text)` | Writes to the mod's log |

The site's native explorer shows each native's hash, wrapper layout and verification evidence.

## Timers, keys and overlays

| In-game API | Behavior |
| --- | --- |
| `vi.every(ms, fn)` | Calls `fn(vi)` at intervals measured in game time. Returns a timer handle for `vi.cancel(timer)`. |
| `vi.game_timer()` | Returns the current tick's 32-bit game timer. |
| `vi.key_down(key)`, `vi.key_pressed(key)` | Read key state and press transitions. Use virtual-key codes or constants such as `vi.keys.F6`. |
| `vi.capture_keys(...)` | Requests that the runtime consume these keys for the current tick, when the adapter supports input capture. |
| `vi.draw_text(x, y, text, color)` | Draws text at pixel coordinates for the current tick. Color is optional and uses `0xRRGGBBAA`. |
| `vi.display_size()` | Returns the display width and height in pixels when available. |
| `vi.host`, `vi.mod` | Report runtime capabilities and the current mod's ID and version. |
| `vi.joaat(text)` | Returns the case-insensitive 32-bit game hash. |

## Menus

Call `vi.show_menu(title, selected, rows)` once per tick to show a menu. Pass a one-based selection and 1 to 12 row labels. Titles and labels are printable UTF-8 up to 120 bytes. Omit the call to hide the menu. `vi.menu_input` is `nil` or one of `toggle`, `up`, `down`, `select` and `back`. In game, F7 toggles the menu by default. Use Up, Down, Enter and Backspace to navigate.

```lua
local open, selected = false, 1
local rows = { "Position", "Heading", "Model" }

return function(vi)
  local input = vi.menu_input
  if input == "toggle" then open = not open end
  if not open then return end
  if input == "down" then selected = selected % #rows + 1 end
  if input == "up" then selected = (selected - 2) % #rows + 1 end
  vi.show_menu("Inspector", selected, rows)
end
```

The [Inspector Menu](../examples/inspector-menu/README.md) example builds on this.

## Limits

Each mod gets 4 MiB of Lua memory. The host provides the `table`, `string`, `math` and `utf8` libraries, with file loading, console output and garbage collector controls removed. `pcall` returns ordinary errors to the script. Instruction and time budget failures end the callback.

In game, each mod gets a default budget of 1 million instructions and 20 ms per tick, with separate limits on native calls, log lines and overlay text. The Lua host disables a mod after five consecutive callback errors. Editing its entry file or package triggers a reload.

## Packages

`mod.json` declares `schema: 1`, `id`, `name`, `version`, `language: "lua"`, `kind` and an `entry` file present in the folder or ZIP. A bundle is a ZIP with a `profile.json` and the original packages under `packages/<id>.zip`. You can install a Lua bundle in game or run it against the demo backend with the terminal preview.

```powershell
cargo run --locked -p palmhook-lua -- preview <path>\vi-mod-bundle.zip
```
