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

Natives that crashed the game in testing, such as `GET_CLOSEST_VEHICLE`, raise an error instead unless the runtime started with `PALMHOOK_ALLOW_HAZARDS=1`. `vi.signature` ends with a `-- hazard:` note for each native on that list. [In-game notes](in-game-notes.md) has the list and what other natives did in play.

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
| `vi.pad_down(button)`, `vi.pad_pressed(button)` | Read controller buttons on any connected pad, held and pressed this tick. See [Controllers](#controllers). |
| `vi.capture_pad(...)` | Requests that the runtime keep these controller buttons from the game for the current tick. |
| `vi.input_device()` | Returns `"gamepad"` or `"keyboard"`, whichever the player used last. |
| `vi.draw_text(x, y, text, color)` | Draws text in the 8x8 bitmap font on a dark box at pixel coordinates for the current tick. Color is optional and uses `0xRRGGBBAA`. See [Drawing a HUD](#drawing-a-hud) for game-style text. |
| `vi.display_size()` | Returns the display width and height in pixels when available. |
| `vi.host`, `vi.mod` | Report runtime capabilities and the current mod's ID and version. |
| `vi.joaat(text)` | Returns the case-insensitive 32-bit game hash. |

## Controllers

The game is played on a controller, so mods can be too. `vi.pad` holds the XInput button bits: `UP`, `DOWN`, `LEFT`, `RIGHT` (the D-pad), `START`, `BACK`, `LS`, `RS` (stick presses), `LB`, `RB`, `A`, `B`, `X` and `Y`. `LT` and `RT` are set while a trigger is pulled past XInput's threshold. The host reads every connected pad once a tick and combines them.

A button is a `vi.pad` value or its name, such as `"A"`. OR values together (`vi.pad.RB | vi.pad.A`) or join names with `+` (`"RB+A"`) for a combination: `vi.pad_down` is true while all of its buttons are held, and `vi.pad_pressed` on the tick the last of them goes down. A button already held when the host starts is not a press.

`vi.capture_pad(...)` keeps buttons from the game for the tick, like `vi.capture_keys`, and the host sends both to the runtime together. Triggers and sticks cannot be kept from the game.

`vi.input_device()` is `"gamepad"` after a button press or a stick pushed past its dead zone, and `"keyboard"` after a key or mouse button goes down. Use it to show the right prompts:

```lua
return function(vi)
  local pad = vi.input_device() == "gamepad"
  if vi.pad_pressed(vi.pad.X) or vi.key_pressed(vi.keys.E) then vi.log("cuffed") end
  local x = 600 + vi.draw_keycap(600, 900, pad and "X" or "E", { size = 28, pad = pad }) + 10
  vi.draw_label(x, 900, "CUFF", { font = "display", size = 24, shadow = true })
end
```

## Drawing a HUD

These calls draw in the mod menu's style: the game's condensed bold face for headings, Segoe UI for body text, and the same panels and key caps. Coordinates and sizes are display pixels; use `vi.display_size()` to place things and to scale them (`height / 1080` is a good scale). Everything a mod draws in a tick is shown in call order, so draw a panel before its text.

| Call | Behavior |
| --- | --- |
| `vi.draw_rect(x, y, w, h, color[, color_bottom[, radius]])` | Fills a rectangle. With `color_bottom`, a vertical gradient from `color` to it. `radius` rounds the corners. Returns whether the runtime draws overlays. |
| `vi.draw_label(x, y, text[, opts])` | Draws one line of text. `y` is the top of its line box, with the capitals in the middle. Returns the drawn width. |
| `vi.measure_text(text[, opts])` | Returns the width and line box height `vi.draw_label` would use. Works outside a tick too, for example while the mod file loads. |
| `vi.draw_keycap(x, y, key_label[, opts])` | Draws a key prompt cap, such as the `E` of "[E] Cuff", and returns its width. |

Label options, all optional:

- `size`: pixel height, 6 to 160. Default 22. The line box is 1.25 times as tall.
- `font`: `"display"` (Bahnschrift condensed bold, the game's heading face; uppercase it yourself), `"body"` (Segoe UI, the default) or `"strong"` (Segoe UI semibold).
- `color`: `0xRRGGBBAA`. Default white.
- `align`: `"left"`, `"center"` or `"right"`. `x` is that edge or the centre.
- `shadow`: `true` adds a soft dark offset, for text straight over the world.
- `tracking`: extra pixels between letters.

Key cap options are `size` (the cap's height, default 22) and `filled` (`true`, the default, is a white cap with dark text; `false` is an outline with white text). With `pad = true` the label is a controller button, a name or `vi.pad` value, drawn as the button: A, B, X and Y as white discs with dark letters, like the game's own prompts (add `colors = true` for green, red, blue and yellow), `LB`, `RB`, `LT`, `RT`, `START` and `BACK` as rounded caps, `LS` and `RS` as sticks, and `UP`, `DOWN`, `LEFT` and `RIGHT` as a D-pad with that arm lit. Face buttons, sticks and the D-pad are `size` square.

The menu's colours, as `0xRRGGBBAA`: white text, `0x26162CFF` ink on white, `0xF070ACFF` pink accents, and a panel from `0x3A1C42EC` at the top to `0x683264E6` at the bottom.

```lua
return function(vi)
  local _, h = vi.display_size()
  local s = (h or 1080) / 1080
  vi.draw_rect(48 * s, 48 * s, 360 * s, 120 * s, 0x3A1C42EC, 0x683264E6, 6 * s)
  vi.draw_label(76 * s, 70 * s, "ON PATROL", { font = "display", size = 38 * s })
  vi.draw_label(76 * s, 118 * s, "Code 2", { font = "strong", size = 19 * s })
  local x = 76 * s + vi.draw_keycap(76 * s, 200 * s, "E", { size = 28 * s }) + 10 * s
  vi.draw_label(x, 199 * s, "CUFF", { font = "display", size = 24 * s, shadow = true })
end
```

Limits per mod and tick: 128 rectangles, 96 labels and key caps together, and 64 `vi.draw_text` lines. Label text is at most 200 printable characters. Positions are clamped to 0 to 4000.

The fonts come from the Windows font folder (or `VI_MOD_MENU_FONTS`, as for the mod menu) and are read once, on first use. Palmhook does not ship them. Without them, labels, key caps and the menu fall back to the bitmap font, and the log says so once.

The host draws the whole tick into one picture the size of what was drawn and uploads it only when something changed, at most ten times a second. Composing a typical HUD (12 labels, 10 rectangles and 3 key caps in a 600 by 400 box) took about 0.6 ms in a release build on an i5-11600K, measured with the `compose_time` test. Keep changing values such as timers to a few updates a second.

## Menus

Call `vi.show_menu(title, selected, rows)` once per tick to show a menu, drawn like the mod menu in the top right corner, with an item counter and key prompts. Menus from several mods stack downwards. Pass a one-based selection and 1 to 12 row labels. Titles and labels are printable UTF-8 up to 120 bytes. Omit the call to hide the menu. `vi.menu_input` is `nil` or one of `toggle`, `up`, `down`, `select` and `back`. In game, F7 or RB + D-pad left toggles the menu by default. Use Up, Down, Enter and Backspace, or the D-pad, A and B, to navigate. While a menu is open these keys and buttons are kept from the game, and the menu's prompts show A and B when the player last used a controller.

The toggle avoids the mod menu's RB + X and RB + D-pad right. To change it, set `PALMHOOK_LUA_MENU_KEY` to a virtual-key code, or `PALMHOOK_LUA_MENU_PAD` to button names joined by `+` (such as `BACK+Y`), a bit mask, or `off`, before starting the runtime. The button that completes the combination is not also navigation.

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
