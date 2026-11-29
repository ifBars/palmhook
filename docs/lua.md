# Lua

> **Status.** The Lua host is not connected to a running game yet. It runs Lua mod bundles against the SDK's demo backend, in a terminal preview, so you can try the API and the package format. In-game mods are written in Rust today; see [Your first mod](first-mod.md).

The Lua host (`crates/palmhook-lua`) runs each enabled Lua package in its own sandboxed Lua 5.4 state. A package is a ZIP with a `mod.json` manifest and an entry file.

## The entry file

The entry file returns a function. The host calls it once per script tick and passes the `vi` table. Keep state in locals captured by the function. They persist across ticks.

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

A function is present only when the active backend supports its native on this build. Entity natives also need `vi.entity`, the handle the adapter shares on this callback.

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

The site's native explorer shows each one's hash, wrapper layout and how it was verified.

## Menus

Call `vi.show_menu(title, selected, rows)` once per callback to show a menu. Pass a one-based selection and 1 to 12 row labels; titles and labels are printable UTF-8 up to 120 bytes. Omit the call to hide the menu. `vi.menu_input` is `nil` or one of `toggle`, `up`, `down`, `select` and `back`.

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

Each package gets a separate state with 4 MiB of memory, a per-callback instruction budget and a bounded log. The host removes `load`, `loadfile`, `dofile`, `collectgarbage`, `print`, `warn`, `pcall` and `xpcall`, and offers only the `table`, `string`, `math` and `utf8` libraries. A mod that exceeds a budget or raises an error is stopped and reported. The others keep running.

## Packages

`mod.json` declares `schema: 1`, `id`, `name`, `version`, `language`, `kind` and an `entry` file present in the ZIP. A bundle is a ZIP with a `profile.json` and the original packages under `packages/<id>.zip`. Run one with the Lua host:

```powershell
cargo run --locked -p palmhook-lua -- preview <path>\vi-mod-bundle.zip
```

A desktop Mod Manager that imports packages and exports bundles is planned as its own app.
