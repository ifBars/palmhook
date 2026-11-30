# Lua

Palmhook runs Lua 5.4 mods through the `palmhook_lua.dll` companion. The companion loads from the runtime's `mods` folder and runs each mod in a separate Lua state on the game's script thread. Native and overlay availability depend on the runtime adapter.

An earlier, 21-check version of the [self-test](../examples/lua/selftest) passed in Story on ScarlettPort 0.5.7 and VIctory-NVIDIA v2026.11.28.01. Both used the Windows release DLL on an RTX 3060 Ti. The script read player coordinates, health, model and the game timer, caught an ordinary Lua error and drew its result on screen. Both runs had changes disabled, and the host refused the health write. Of the 1,191 verified wrappers, 488 were callable in that mode. That version predates `vec3`, `json`, `msgpack` and `require`. The current self-test has 23 checks and so far has run only against the stand-in game in the host's tests.

## Start a mod

Copy [`templates/lua-mod`](../templates/lua-mod) somewhere outside the game folder and open it in VS Code with the [Lua extension](https://marketplace.visualstudio.com/items?itemName=sumneko.lua) (LuaLS). Its `.luarc.json` loads `types/palmhook.lua`, which describes `vi`, `vec3`, `json`, `msgpack` and every catalogued native. The editor then completes native names, shows each native's parameters and result, and flags a wrong argument type, a wrong argument count, a misspelt field or a library the sandbox does not provide.

Rename `my-lua-mod` and change the `id` in its `mod.json`, then copy that folder (not the whole template) into `mods\lua\`. Any editor that uses LuaLS reads the same `.luarc.json`.

`types/palmhook.lua` is generated from the native catalog. Get it again from the repository when you update Palmhook.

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

## Positions: `vec3`

Natives take and return positions and directions as `vec3` values. Make one with `vec3(x, y, z)`.

```lua
local here = vi.natives.GET_ENTITY_COORDS(ped)       -- a vec3
local ahead = here + vec3(0, 5, 0)
vi.log(tostring(here) .. " is " .. here:distance(ahead) .. " m away")
vi.natives.SET_ENTITY_COORDS(ped, ahead)              -- needs VI_COMPANION_MUTATION=1
```

| Part | What it does |
| --- | --- |
| `v.x`, `v.y`, `v.z` | The components. A `vec3` never changes; arithmetic and methods return new values. |
| `a + b`, `a - b`, `-a` | Component-wise sum, difference and negation. |
| `v * n`, `n * v`, `v / n` | Scale by a number. `a * b` and `a / b` work component by component. |
| `a == b` | True when all three components are equal. |
| `v:length()`, `v:length_squared()` | Length, and its square for cheaper comparisons. |
| `v:normalized()` | Length 1 in the same direction, or a zero vector. |
| `a:dot(b)`, `a:cross(b)` | Dot and cross products. |
| `a:distance(b)`, `a:distance_2d(b)` | Distance, and distance ignoring height. |
| `a:lerp(b, t)` | The point `t` of the way from `a` to `b`. |
| `v:unpack()` | `x, y, z` as three numbers. |
| `tostring(v)` | Text such as `vec3(1.5, -2, 30.25)`. |

`GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD` returns the ground height and its normal as a `vec3`. Screen projection still returns two numbers, `x, y`, or `nil, nil` off screen.

## Several files

A mod can split its code across files. `require("lib.util")` runs `lib/util.lua`, or `lib/util/init.lua`, from the same mod once and returns what that file returned. Later calls return the same value. Errors name the file and line, such as `my-mod/lib/util.lua:5: boom`. `require` cannot reach files outside the mod or Lua's standard modules.

A mod holds at most 64 Lua files and 1 MiB of Lua in all, with each file at most 128 KiB. In a folder, the host looks four folder levels deep and skips hidden folders. Editing any of the mod's Lua files reloads it.

## Saving data: `json` and `msgpack`

`json.encode(value)` and `json.decode(text)` convert between Lua values and JSON. `msgpack.encode` and `msgpack.decode` do the same with MessagePack, a compact binary form that also keeps number keys and binary strings.

```lua
local text = json.encode({ spot = here, visits = 3 })  -- {"spot":{"x":..,"y":..,"z":..},"visits":3}
local back = json.decode(text)
```

- A table whose keys are 1, 2, 3 and so on is an array. A few missing entries become `null`. Any other table is an object, with its keys sorted, so the same table always gives the same text.
- An empty table is an object. Use `json.array()` or `json.array(t)` for an empty array. Arrays from `decode` keep that mark, so they encode as arrays again.
- `json.null` stands for null. Decoded nulls are `json.null`, not `nil`, so they keep their place in arrays.
- A `vec3` encodes as an object with `x`, `y` and `z`. Functions, entities and tables that contain themselves raise an error.
- `json.encode(value, { pretty = true })` indents the output.
- Encoded output is limited to 4 MiB, and nesting to 128 levels.

To keep data between runs, save it as a small file of the mod's own:

```lua
local saved = vi.load("spot.json")          -- nil on the first run
if not saved then
    vi.save("spot.json", json.encode({ x = here.x, y = here.y, z = here.z }))
end
```

| Call | Does |
| --- | --- |
| `vi.save(name, text)` | Writes `text` as `name`, replacing an older file of that name. Returns `true`. |
| `vi.load(name)` | Returns the saved text, or `nil` if there is none. |
| `vi.remove(name)` | Removes the file. Returns whether there was one. |

- Each mod has its own folder, `lua-data/<mod id>` beside the Lua mods folder (`mods/lua-data/<id>` with the usual layout). A mod cannot reach any other file.
- Names are letters, digits, `-`, `_` and one `.`, at most 64 characters.
- A file holds at most 1 MiB, and a mod keeps at most 32 files.
- A save writes a temporary file and then replaces the old one, so a crash during a save never leaves half a file.

## Natives on `vi`

A native function is present only when the active backend supports it on this build. In game, call it by catalog name through `vi.natives.GET_ENTITY_COORDS(ped)`, by lowercase name through `vi.get_entity_coords(ped)`, or through `vi.invoke(name_or_hash, ...)`. Use `vi.signature(name)` for the Lua signature. Call natives from a tick or timer callback.

`vi.player_ped()` returns the player's entity handle or `nil`. Pass that handle directly to natives that accept an entity. Use `vi.mutation` to check whether the runtime started with `VI_COMPANION_MUTATION=1`. Calls to state-changing natives fail without that setting.

The terminal preview exposes the subset below using demo data. There, `vi.entity` and `vi.character` are the handles provided by the preview backend.

| Call | Returns |
| --- | --- |
| `vi.does_entity_exist(entity)` | Boolean |
| `vi.get_entity_model(entity)` | Model hash |
| `vi.get_entity_coords(entity)` | `vec3` |
| `vi.get_entity_heading(entity)` | Heading in degrees |
| `vi.get_game_timer()` | Raw 32-bit timer that can wrap |
| `vi.get_perschar_outfit(character)` | Outfit ID |
| `vi.get_screen_coord_from_world_coord(position)` | `x, y` on success, or `nil, nil` |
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

Each mod gets 4 MiB of Lua memory. The host provides the `table`, `string`, `math` and `utf8` libraries, `vec3`, `json`, `msgpack` and `require`, with file loading, console output and garbage collector controls removed. `pcall` returns ordinary errors to the script. Instruction and time budget failures end the callback.

In game, each mod gets a default budget of 1 million instructions and 20 ms per tick, with separate limits on native calls, log lines and overlay text. The Lua host disables a mod after five consecutive callback errors. Editing its entry file or package triggers a reload.

## Packages

`mod.json` declares `schema: 1`, `id`, `name`, `version`, `language: "lua"`, `kind` and an `entry` file present in the folder or ZIP. A bundle is a ZIP with a `profile.json` and the original packages under `packages/<id>.zip`. You can install a Lua bundle in game or run it against the demo backend with the terminal preview.

```powershell
cargo run --locked -p palmhook-lua -- preview <path>\vi-mod-bundle.zip
```
