# Inspector Menu

A Lua example with a row selector and Entity and Session pages. The Entity page reads model, heading, position and screen projection. The Session page reads the game timer and current outfit.

Copy this folder into `mods\lua\` to use it with the in-game companion. Press F7, or RB + D-pad left on a controller, to open it. The terminal preview runs the same mod against demo data. [Lua guide](../../docs/lua.md)

To run it in the terminal, put it in a bundle: a ZIP holding `profile.json` and the package ZIP under `packages/inspector-menu.zip`.

```json
{ "schema": 1, "enabled": [ { "id": "inspector-menu", "version": "0.1.0", "language": "lua" } ] }
```

```powershell
cargo run --locked -p palmhook-lua -- menu <bundle.zip> inspector-menu
```

Use W or S to move, B to go back, M to toggle and Q to quit, pressing Enter after each letter. Press Enter on an empty line to select.
